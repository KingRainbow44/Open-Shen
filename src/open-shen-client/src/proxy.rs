//! The exports of the client's own `Astrolabe.dll`, forwarded to its renamed original.

/// The client's `Astrolabe.dll`, renamed; the forwarders load it by this name.
pub const ORIGINAL_DLL: &str = "Astrolabe.dll.orig";

/// Every export of the 7.2 client's `Astrolabe.dll`, sorted; the game P/Invokes them by name.
pub const ASTROLABE_EXPORTS: [&str; 47] = [
    "Astrolabe_AddDetectionThread",
    "Astrolabe_BuriedReport",
    "Astrolabe_CrashReport",
    "Astrolabe_CrashReportSetCustomData",
    "Astrolabe_DisableBuried",
    "Astrolabe_EnableAreaSensitive",
    "Astrolabe_EnableHttpProxy",
    "Astrolabe_GameLogReport",
    "Astrolabe_GetCurrentTime",
    "Astrolabe_GetLocalTime",
    "Astrolabe_GetOccurTime",
    "Astrolabe_Init",
    "Astrolabe_InstallCrashReport",
    "Astrolabe_InstallGameLog",
    "Astrolabe_InstallHang",
    "Astrolabe_InstallLogPlugin",
    "Astrolabe_InstallMemMonitor",
    "Astrolabe_InstallReplay",
    "Astrolabe_IsLastLaunchCrashed",
    "Astrolabe_LogPluginClose",
    "Astrolabe_LogPluginDisableCallback",
    "Astrolabe_LogPluginFlush",
    "Astrolabe_LogPluginSetUploadConfig",
    "Astrolabe_LogPluginSetUploadSeperateConfig",
    "Astrolabe_LogPluginUpload",
    "Astrolabe_LogPluginUploadWithAttachment",
    "Astrolabe_LogPluginWrite",
    "Astrolabe_OnHang",
    "Astrolabe_RemoveDetectionThread",
    "Astrolabe_ReplayFightingReport",
    "Astrolabe_ReplayReport",
    "Astrolabe_SendHeartBeat",
    "Astrolabe_SetConfig",
    "Astrolabe_SetCustomData",
    "Astrolabe_SetFtcSwitch",
    "Astrolabe_SetJavaVM",
    "Astrolabe_SetLrsag",
    "Astrolabe_SetNetworkStateFunction",
    "Astrolabe_SetReportEnv",
    "Astrolabe_SetWindowThreadId",
    "Astrolabe_Start",
    "Astrolabe_StartAcc",
    "Astrolabe_StartReport",
    "Astrolabe_StartWithoutReport",
    "Astrolabe_StartWithoutReportAndTime",
    "Astrolabe_TimeDestroy",
    "Astrolabe_UploadFileByChunks",
];

/// The MSVC linker's forwarder syntax, `/EXPORT:<name>=Astrolabe.dll.orig.<name>`.
pub fn export_arg(name: &str) -> String {
    format!("/EXPORT:{name}={ORIGINAL_DLL}.{name}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_arg_forwards_a_name_to_the_same_name_in_the_original() {
        assert_eq!(
            export_arg("Astrolabe_Init"),
            "/EXPORT:Astrolabe_Init=Astrolabe.dll.orig.Astrolabe_Init"
        );
    }

    #[test]
    fn the_export_list_is_the_47_sorted_astrolabe_names_of_the_7_2_client() {
        assert!(ASTROLABE_EXPORTS.is_sorted_by(|a, b| a < b));
        assert!(ASTROLABE_EXPORTS.iter().all(|name| {
            name.strip_prefix("Astrolabe_")
                .is_some_and(|rest| !rest.is_empty())
        }));
        assert_eq!(
            ASTROLABE_EXPORTS.first(),
            Some(&"Astrolabe_AddDetectionThread")
        );
        assert_eq!(
            ASTROLABE_EXPORTS.last(),
            Some(&"Astrolabe_UploadFileByChunks")
        );
    }
}
