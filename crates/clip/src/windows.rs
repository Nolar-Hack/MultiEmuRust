//! Les encodeurs de Windows (Media Foundation).

use crate::Packet;
use std::mem::ManuallyDrop;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{GUID, Interface, Result as Win};

#[cfg(test)]
pub const PRESENT: bool = true;
/// Échantillons que l'encodeur de son ajoute au début.
pub const AHEAD: usize = 1024;

struct Machine { t: IMFTransform, room: u32 }

fn start() -> Win<()> {
    // SAFETY : sans argument à garder en vie ; sans effet si c'est déjà fait sur ce fil.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_LITE)
    }
}

fn kind(major: &GUID, sub: &GUID, more: &[(&GUID, u32)], pairs: &[(&GUID, (u32, u32))]) -> Win<IMFMediaType> {
    // SAFETY : un objet neuf, rempli de valeurs simples.
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, major)?;
        t.SetGUID(&MF_MT_SUBTYPE, sub)?;
        for (k, v) in more { t.SetUINT32(*k, *v)? }
        for (k, (a, b)) in pairs { t.SetUINT64(*k, (*a as u64) << 32 | *b as u64)? }
        Ok(t)
    }
}

impl Machine {
    fn new(id: &GUID, before: impl Fn(&IMFTransform) -> Win<()>, input: &IMFMediaType, output: &IMFMediaType) -> Win<Self> {
        start()?;
        // SAFETY : COM est prêt sur ce fil, et les types vivent jusqu'à la fin des appels.
        unsafe {
            let t: IMFTransform = CoCreateInstance(id, None, CLSCTX_INPROC_SERVER)?;
            before(&t)?;
            // Le son veut son entrée d'abord, l'image sa sortie : on essaie l'un puis l'autre.
            if t.SetOutputType(0, output, 0).is_ok() {
                t.SetInputType(0, input, 0)?;
            } else {
                t.SetInputType(0, input, 0)?;
                t.SetOutputType(0, output, 0)?;
            }
            t.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            t.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            let room = t.GetOutputStreamInfo(0)?.cbSize.max(1 << 16);
            Ok(Self { t, room })
        }
    }
    /// Donne des données ; temps et durée en dixièmes de microseconde. Faux si l'encodeur est plein.
    fn give(&self, len: usize, time: i64, long: i64, fill: &mut dyn FnMut(&mut [u8])) -> Win<bool> {
        // SAFETY : le tampon a `len` octets, et reste verrouillé tant qu'on y écrit.
        unsafe {
            let b = MFCreateMemoryBuffer(len as u32)?;
            let mut p = std::ptr::null_mut();
            b.Lock(&mut p, None, None)?;
            let to = std::slice::from_raw_parts_mut(p, len);
            to.fill(0);
            fill(to);
            b.Unlock()?;
            b.SetCurrentLength(len as u32)?;
            let s = MFCreateSample()?;
            s.AddBuffer(&b)?;
            s.SetSampleTime(time)?;
            s.SetSampleDuration(long)?;
            match self.t.ProcessInput(0, &s, 0) {
                Ok(()) => Ok(true),
                Err(e) if e.code() == MF_E_NOTACCEPTING => Ok(false),
                Err(e) => Err(e),
            }
        }
    }
    /// Ce qui est prêt : données, temps, et si l'image est complète.
    fn take(&self) -> Win<Option<(Vec<u8>, i64, bool)>> {
        // SAFETY : l'échantillon est à nous ; `ManuallyDrop` est vidé avant la fin.
        unsafe {
            let s = MFCreateSample()?;
            s.AddBuffer(&MFCreateMemoryBuffer(self.room)?)?;
            let mut out = [MFT_OUTPUT_DATA_BUFFER { dwStreamID: 0, pSample: ManuallyDrop::new(Some(s.clone())), dwStatus: 0, pEvents: ManuallyDrop::new(None) }];
            let mut status = 0;
            let r = self.t.ProcessOutput(0, &mut out, &mut status);
            let [o] = &mut out;
            ManuallyDrop::drop(&mut o.pSample);
            ManuallyDrop::drop(&mut o.pEvents);
            match r {
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(None),
                r => r?,
            }
            let b = s.ConvertToContiguousBuffer()?;
            let (mut p, mut n) = (std::ptr::null_mut(), 0);
            b.Lock(&mut p, None, Some(&mut n))?;
            let d = std::slice::from_raw_parts(p, n as usize).to_vec();
            b.Unlock()?;
            Ok(Some((d, s.GetSampleTime().unwrap_or(0), s.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0)))
        }
    }
}

fn say(what: &str) -> impl Fn(windows::core::Error) -> String { move |e| format!("Windows n'a pas pu encoder {what} : {}", e.message()) }

/// Rien à régler ici.
pub fn settle() {}

pub struct Video { m: Machine, api: ICodecAPI, size: (usize, usize), long: i64 }

impl Video {
    pub fn new(w: usize, h: usize, fps: f64, rate: u32) -> Result<Self, String> {
        let make = || -> Win<Self> {
            let pairs = [(&MF_MT_FRAME_SIZE, (w as u32, h as u32)), (&MF_MT_FRAME_RATE, ((fps * 1000.0) as u32, 1000)), (&MF_MT_PIXEL_ASPECT_RATIO, (1, 1))];
            start()?;
            let input = kind(&MFMediaType_Video, &MFVideoFormat_NV12, &[(&MF_MT_INTERLACE_MODE, 2)], &pairs)?;
            let output = kind(&MFMediaType_Video, &MFVideoFormat_H264, &[(&MF_MT_INTERLACE_MODE, 2), (&MF_MT_AVG_BITRATE, rate), (&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Main.0 as u32)], &pairs)?;
            let m = Machine::new(&CMSH264EncoderMFT, |t| {
                let api: ICodecAPI = t.cast()?;
                // Des images rendues dans l'ordre, sans attendre. Un refus ne gêne pas.
                // SAFETY : clés et valeurs vivent pendant l'appel.
                unsafe {
                    let _ = api.SetValue(&CODECAPI_AVLowLatencyMode, &VARIANT::from(true));
                    let _ = api.SetValue(&CODECAPI_AVEncMPVDefaultBPictureCount, &VARIANT::from(0u32));
                }
                Ok(())
            }, &input, &output)?;
            Ok(Self { api: m.t.cast()?, m, size: (w, h), long: (1e7 / fps) as i64 })
        };
        make().map_err(say("l'image"))
    }
    /// Encode une image. Rend faux si elle a été sautée.
    pub fn feed(&mut self, time: i64, key: bool, fill: &mut dyn FnMut(&mut [u8], usize, usize), out: &mut Vec<Packet>) -> Result<bool, String> {
        let (w, h) = self.size;
        // SAFETY : comme dans `new`.
        if key { unsafe { let _ = self.api.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &VARIANT::from(1u32)); } }
        let taken = self.m.give(w * h * 3 / 2, time * 10, self.long, &mut |d| fill(d, w, h)).map_err(say("l'image"))?;
        while let Some((data, time, key)) = self.m.take().map_err(say("l'image"))? { out.push(Packet { time: time / 10, key, data }) }
        Ok(taken)
    }
}

pub fn aac(pcm: &[[i16; 2]], hz: u32, rate: u32) -> Result<Vec<Vec<u8>>, String> {
    let make = || -> Win<Vec<Vec<u8>>> {
        start()?;
        let common = [(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16), (&MF_MT_AUDIO_SAMPLES_PER_SECOND, hz), (&MF_MT_AUDIO_NUM_CHANNELS, 2)];
        let input = kind(&MFMediaType_Audio, &MFAudioFormat_PCM, &[&common[..], &[(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4), (&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, hz * 4)]].concat(), &[])?;
        let output = kind(&MFMediaType_Audio, &MFAudioFormat_AAC, &[&common[..], &[(&MF_MT_AAC_PAYLOAD_TYPE, 0), (&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, rate / 8)]].concat(), &[])?;
        let m = Machine::new(&AACMFTEncoder, |_| Ok(()), &input, &output)?;
        let mut out = vec![];
        for (i, part) in pcm.chunks(4096).enumerate() {
            let at = |n: usize| n as i64 * 10_000_000 / hz as i64;
            let mut fill = |d: &mut [u8]| for (o, s) in d.chunks_exact_mut(2).zip(part.iter().flatten()) { o.copy_from_slice(&s.to_le_bytes()) };
            while !m.give(part.len() * 4, at(i * 4096), at(part.len()), &mut fill)? {
                match m.take()? { Some(p) => out.push(p.0), None => break }
            }
            while let Some(p) = m.take()? { out.push(p.0) }
        }
        // SAFETY : l'encodeur est vivant ; il rend ce qu'il gardait.
        unsafe { m.t.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)? }
        while let Some(p) = m.take()? { out.push(p.0) }
        Ok(out)
    };
    make().map_err(say("le son"))
}
