//! The battery that Android shows: the one of the computer, or values chosen by a developer.

use serde::Deserialize;
use serde::Serialize;
use windows::Win32::System::Power::GetSystemPowerStatus;
use windows::Win32::System::Power::SYSTEM_POWER_STATUS;

/// In `BatteryFlag`.
const NO_BATTERY: u8 = 128;
const UNKNOWN: u8 = 255;
/// In `ACLineStatus`.
const ON_MAINS: u8 = 1;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Battery {
    /// In percent.
    #[serde(deserialize_with = "percent")]
    pub level: u8,
    pub plugged: bool,
}

fn percent<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<u8, D::Error> {
    let level = u8::deserialize(deserializer)?;
    if level > 100 {
        return Err(serde::de::Error::custom("a level is at most 100"));
    }
    Ok(level)
}

impl Battery {
    /// Android cannot hide its battery: a computer without one shows a full battery that charges.
    pub fn of_computer() -> Self {
        const MAINS: Battery = Battery {
            level: 100,
            plugged: true,
        };
        let mut status = SYSTEM_POWER_STATUS::default();
        // SAFETY: `status` outlives the call.
        if unsafe { GetSystemPowerStatus(&mut status) }.is_err()
            || status.BatteryFlag & NO_BATTERY != 0
            || status.BatteryFlag == UNKNOWN
            || status.BatteryLifePercent > 100
        {
            return MAINS;
        }
        Self {
            level: status.BatteryLifePercent,
            plugged: status.ACLineStatus == ON_MAINS,
        }
    }
}
