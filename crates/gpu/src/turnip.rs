//! Turnip, le pilote libre des puces Adreno, chargé par l'application elle-même : rien ne change dans le système.
//! Android ne le proposera pas tout seul, on lui parle donc comme le fait Android avec ses propres pilotes.

use ash::vk;
use std::ffi::{CStr, CString, c_char, c_int, c_void};

/// Les entêtes d'Android pour ses modules matériels (`hardware.h`, `hwvulkan.h`).
#[repr(C)]
struct Module { tag: u32, versions: [u16; 2], id: *const c_char, name: *const c_char, author: *const c_char, methods: *const Methods }
#[repr(C)]
struct Methods { open: Option<unsafe extern "C" fn(*const Module, *const c_char, *mut *const Device) -> c_int> }
#[repr(C)]
struct Device { tag: u32, version: u32, module: *const Module, reserved: [u64; 12], close: *const c_void, list: *const c_void, create: *const c_void, find: Option<vk::PFN_vkGetInstanceProcAddr> }
/// « HWMT », la marque de tout module matériel.
const TAG: u32 = u32::from_be_bytes(*b"HWMT");

/// `path` : le fichier du pilote, ou son nom seul s'il est livré avec l'application.
pub fn instance(path: &str) -> Result<wgpu::Instance, String> {
    use wgpu::hal::api::Vulkan;
    let e = |e: &dyn std::fmt::Display| e.to_string();
    let file = CString::new(path).map_err(|x| e(&x))?;
    // Sans cela, ce pilote oublie parfois de vider ses réserves après un effacement complet : des carrés noirs
    // restent dans un coin (Tales of Eternia). SAFETY : le pilote n'est pas encore chargé, lui seul lit ce réglage.
    if std::env::var_os("TU_DEBUG").is_none() { unsafe { std::env::set_var("TU_DEBUG", "flushall") } }
    // SAFETY : le pilote suit le format d'Android, vérifié par sa marque ; il reste chargé jusqu'à la fin.
    unsafe {
        let lib = libc::dlopen(file.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
        if lib.is_null() { return Err(CStr::from_ptr(libc::dlerror()).to_string_lossy().into_owned()) }
        let module = libc::dlsym(lib, c"HMI".as_ptr()) as *const Module;
        if module.is_null() || (*module).tag != TAG { return Err("ce n'est pas un pilote".into()) }
        let open = (*(*module).methods).open.ok_or("pilote incomplet")?;
        let mut device = std::ptr::null();
        let code = open(module, c"vk0".as_ptr(), &mut device);
        if code != 0 || device.is_null() { return Err(format!("le pilote refuse de s'ouvrir ({code})")) }
        let entry = ash::Entry::from_static_fn(ash::StaticFn { get_instance_proc_addr: (*device).find.ok_or("pilote incomplet")? });
        let version = entry.try_enumerate_instance_version().map_err(|x| e(&x))?.unwrap_or(vk::API_VERSION_1_0);
        let flags = wgpu::InstanceFlags::empty();
        let names = wgpu::hal::vulkan::Instance::desired_extensions(&entry, version, flags).map_err(|x| e(&x))?;
        let app = vk::ApplicationInfo::default().application_name(c"MultiEmuRust").api_version(version.min(vk::API_VERSION_1_3));
        let list: Vec<_> = names.iter().map(|n| n.as_ptr()).collect();
        let raw = entry.create_instance(&vk::InstanceCreateInfo::default().application_info(&app).enabled_extension_names(&list), None).map_err(|x| e(&x))?;
        let hal = wgpu::hal::vulkan::Instance::from_raw(entry, raw, version.min(vk::API_VERSION_1_3), 0, None, names, flags, Default::default(), false, None).map_err(|x| e(&x))?;
        Ok(wgpu::Instance::from_hal::<Vulkan>(hal))
    }
}

/// Le pilote mis de côté dans ce dossier, avec les deux petites bibliothèques qu'il réclame.
pub fn spare(dir: &std::path::Path) -> Result<wgpu::Instance, String> {
    let file = dir.join("libvulkan_freedreno.so");
    if !file.is_file() { return Err("rien de côté".into()) }
    for n in ["libhardware.so", "libsync.so"] {
        let path = CString::new(dir.join(n).to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
        // SAFETY : nos propres fichiers, qui restent chargés ; le pilote les retrouve ensuite par leur nom.
        if unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) }.is_null() { return Err(format!("{n} refusé")) }
    }
    instance(&file.to_string_lossy())
}

/// Dans le journal d'Android, où une application ne peut pas écrire autrement.
pub fn say(text: &str) {
    #[link(name = "log")]
    unsafe extern "C" { fn __android_log_write(level: c_int, tag: *const c_char, text: *const c_char) -> c_int; }
    if let Ok(t) = CString::new(text) { unsafe { __android_log_write(4, c"MultiEmuRust".as_ptr(), t.as_ptr()); } }
}
