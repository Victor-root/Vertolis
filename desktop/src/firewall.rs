//! Lets the devices of the network through the firewall of Windows when Android shares its network: to
//! this program, which brings TCP connections to the apps, and to the engine, which brings UDP. Only an
//! administrator can change the rules, any user can read them.

use std::path::Path;
use std::path::PathBuf;

use anyhow::Result;
use windows::Win32::Foundation::VARIANT_FALSE;
use windows::Win32::Foundation::VARIANT_TRUE;
use windows::Win32::NetworkManagement::WindowsFirewall::INetFwPolicy2;
use windows::Win32::NetworkManagement::WindowsFirewall::INetFwRule;
use windows::Win32::NetworkManagement::WindowsFirewall::INetFwRules;
use windows::Win32::NetworkManagement::WindowsFirewall::NET_FW_ACTION_ALLOW;
use windows::Win32::NetworkManagement::WindowsFirewall::NET_FW_ACTION_BLOCK;
use windows::Win32::NetworkManagement::WindowsFirewall::NET_FW_PROFILE2_ALL;
use windows::Win32::NetworkManagement::WindowsFirewall::NET_FW_RULE_DIR_IN;
use windows::Win32::NetworkManagement::WindowsFirewall::NetFwPolicy2;
use windows::Win32::NetworkManagement::WindowsFirewall::NetFwRule;
use windows::Win32::System::Com::CLSCTX_INPROC_SERVER;
use windows::Win32::System::Com::CoCreateInstance;
use windows::Win32::System::Com::IDispatch;
use windows::Win32::System::Ole::IEnumVARIANT;
use windows::Win32::System::Variant::VARIANT;
use windows::core::BSTR;
use windows::core::Interface;

use crate::paths::Installed;

/// Windows shows them under these names.
fn programs() -> Result<[(&'static str, PathBuf); 2]> {
    Ok([
        ("Vertolis", std::env::current_exe()?),
        ("Vertolis engine", Installed::locate()?.engine),
    ])
}

fn rules() -> Result<INetFwRules> {
    // SAFETY: the module of the firewall is part of Windows.
    let policy: INetFwPolicy2 = unsafe { CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER) }?;
    // SAFETY: trivially safe.
    Ok(unsafe { policy.Rules() }?)
}

/// Whether the rules of Vertolis let the devices through to the programs of this installation.
pub fn is_open() -> Result<bool> {
    let rules = rules()?;
    let programs = programs()?;
    for (name, program) in &programs {
        // SAFETY: the strings outlive the calls.
        let is_open = unsafe {
            rules.Item(&BSTR::from(*name)).is_ok_and(|rule| {
                is_for(&rule, program)
                    && rule.Enabled().is_ok_and(|enabled| enabled.as_bool())
                    && rule.Action().is_ok_and(|action| action == NET_FW_ACTION_ALLOW)
            })
        };
        if !is_open {
            return Ok(false);
        }
    }
    Ok(blocking(&rules, &programs)?.is_empty())
}

/// Replaces the rules, which may lead to the programs of an earlier installation.
pub fn open() -> Result<()> {
    close()?;
    let rules = rules()?;
    let programs = programs()?;
    for rule in blocking(&rules, &programs)? {
        // SAFETY: trivially safe.
        unsafe { rule.SetEnabled(VARIANT_FALSE) }?;
    }
    for (name, program) in programs {
        // SAFETY: the strings outlive the calls.
        unsafe {
            let rule: INetFwRule = CoCreateInstance(&NetFwRule, None, CLSCTX_INPROC_SERVER)?;
            rule.SetName(&BSTR::from(name))?;
            rule.SetApplicationName(&BSTR::from(program.to_string_lossy().as_ref()))?;
            rule.SetDirection(NET_FW_RULE_DIR_IN)?;
            rule.SetAction(NET_FW_ACTION_ALLOW)?;
            // The user shares the network of Android on the networks that they trust, whatever Windows
            // calls them.
            rule.SetProfiles(NET_FW_PROFILE2_ALL.0)?;
            rule.SetEnabled(VARIANT_TRUE)?;
            rules.Add(&rule)?;
        }
    }
    log::info!("the firewall lets the devices of the network through");
    Ok(())
}

pub fn close() -> Result<()> {
    let rules = rules()?;
    for (name, _) in programs()? {
        // SAFETY: the string outlives the call.
        unsafe { rules.Remove(&BSTR::from(name)) }?;
    }
    Ok(())
}

/// The rules that keep the devices out of the programs, which would win over those of Vertolis. Windows
/// makes them when the user dismisses its question about a program that waits for connections.
fn blocking(rules: &INetFwRules, programs: &[(&str, PathBuf)]) -> Result<Vec<INetFwRule>> {
    // SAFETY: trivially safe.
    let all: IEnumVARIANT = unsafe { rules._NewEnum() }?.cast()?;
    let mut found = Vec::new();
    loop {
        let mut item = [VARIANT::default()];
        let mut fetched = 0;
        // SAFETY: the buffer holds as many items as asked for.
        unsafe { all.Next(&mut item, &mut fetched) }.ok()?;
        if fetched == 0 {
            return Ok(found);
        }
        let rule: INetFwRule = IDispatch::try_from(&item[0])?.cast()?;
        // SAFETY: trivially safe.
        let is_blocking = unsafe {
            rule.Enabled().is_ok_and(|enabled| enabled.as_bool())
                && rule.Action().is_ok_and(|action| action == NET_FW_ACTION_BLOCK)
                && rule
                    .Direction()
                    .is_ok_and(|direction| direction == NET_FW_RULE_DIR_IN)
        };
        if is_blocking && programs.iter().any(|(_, program)| is_for(&rule, program)) {
            found.push(rule);
        }
    }
}

fn is_for(rule: &INetFwRule, program: &Path) -> bool {
    // SAFETY: trivially safe.
    unsafe { rule.ApplicationName() }
        .is_ok_and(|path| path.to_string().eq_ignore_ascii_case(&program.to_string_lossy()))
}
