//! Liste des consoles disponibles : le seul endroit à compléter pour en ajouter une.

use emu_core::System;

pub fn all() -> impl Iterator<Item = &'static System> {
    sys_gb::SYSTEMS.iter().chain(&sys_sms::SYSTEMS).chain(&sys_md::SYSTEMS).chain(&sys_nes::SYSTEMS).chain(&sys_snes::SYSTEMS).chain(&sys_gba::SYSTEMS).chain(&sys_ps1::SYSTEMS).chain(&sys_n64::SYSTEMS).chain(&sys_psp::SYSTEMS)
}
