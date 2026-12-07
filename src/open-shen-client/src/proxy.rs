//! The exports of the client's own `Astrolabe.dll`, forwarded to its renamed original.

/// The original as `AstrolabeOrig.dll` beside the executable. No dot, so no loader splits it.
pub const ORIGINAL_DLL: &str = "AstrolabeOrig";

/// Every export of the 7.2 client's `Astrolabe.dll`, sorted. The game P/Invokes them by name.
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

/// The MSVC linker's forwarder syntax, `/EXPORT:<name>=AstrolabeOrig.<name>`.
pub fn export_arg(name: &str) -> String {
    format!("/EXPORT:{name}={ORIGINAL_DLL}.{name}")
}

#[cfg(test)]
mod tests {
    use rsa::sha2::{Digest, Sha256};

    use super::*;

    #[test]
    fn export_arg_forwards_a_name_to_the_same_name_in_the_original() {
        assert_eq!(
            export_arg("Astrolabe_Init"),
            "/EXPORT:Astrolabe_Init=AstrolabeOrig.Astrolabe_Init"
        );
    }

    #[test]
    fn every_forwarder_has_one_dot_between_module_and_name() {
        for name in ASTROLABE_EXPORTS {
            let arg = export_arg(name);
            let (_, forwarder) = arg.split_once('=').unwrap();
            assert_eq!(forwarder.matches('.').count(), 1, "{forwarder}");
        }
    }

    // Export names of the 7.2 client's `Astrolabe.dll` (llvm-readobj), sorted, joined by `\n`.
    const CLIENT_EXPORTS_SHA256: &str =
        "bde669e0b850b3dc9c0186b67a0ea94b1892cf1f18d56424cdbc892a0decfb7f";

    #[test]
    fn the_export_list_matches_the_7_2_client_astrolabe_dll() {
        let digest = Sha256::digest(ASTROLABE_EXPORTS.join("\n"));
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, CLIENT_EXPORTS_SHA256);
    }
}
