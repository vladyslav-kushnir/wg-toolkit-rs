//! A client's request to turn a vehicle's setting on or off (auto load, auto repair...), as
//! `Inventory.changeVehicleSetting` sends it in a `CMD_VEH_SETTINGS` command:
//! `doCmdInt4(vehicle, setting, is on, source)`. From decompiled source,
//! `account_helpers/Inventory.py:410-418`. The source, which part of the client asked,
//! is not used.

/// What a client asks to change of a vehicle's settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VehicleSettingRequest {
    /// The vehicle's inventory id.
    vehicle: i64,
    /// The `VEHICLE_SETTINGS_FLAG` to change.
    setting: i64,
    /// Whether to turn it on, else off.
    enabled: bool,
}

impl VehicleSettingRequest {

    /// The request of these command arguments.
    pub fn from_args(vehicle: i64, setting: i64, enabled: i64) -> Self {
        Self {
            vehicle,
            setting,
            enabled: enabled != 0,
        }
    }

    /// The vehicle's inventory id.
    pub fn vehicle(&self) -> i64 {
        self.vehicle
    }

    /// The `VEHICLE_SETTINGS_FLAG` to change.
    pub fn setting(&self) -> i64 {
        self.setting
    }

    /// Whether to turn it on, else off.
    pub fn enabled(&self) -> bool {
        self.enabled
    }

}


#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn auto_load_off() {
        let request = VehicleSettingRequest::from_args(3, 4, 0);
        assert_eq!(request.vehicle(), 3);
        assert_eq!(request.setting(), 4);
        assert!(!request.enabled());
        assert!(VehicleSettingRequest::from_args(3, 4, 1).enabled());
    }

}
