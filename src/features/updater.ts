// In-app updates: installers are published on GitHub Releases and verified against the public key
// in tauri.conf.json before they are installed.
import { getVersion } from "@tauri-apps/api/app";
import { check } from "@tauri-apps/plugin-updater";
import { useDialogs } from "@/components/overlays";
import { errorMessage } from "@/lib/api";
import { toast } from "@/stores/ui";

let checking = false;

/** Look for an update. `manual` reports "up to date" and errors; the startup check stays quiet. */
export async function checkForUpdate(manual: boolean) {
  if (checking) return;
  checking = true;
  try {
    const update = await check();
    if (!update) {
      if (manual) toast(`You have the latest version (${await getVersion()})`);
      return;
    }
    useDialogs.getState().open({
      kind: "confirm",
      title: `Update to ${update.version}?`,
      message: "Musictify will download the update, close and install it. Your library and settings are kept.",
      confirmLabel: "Update now",
      onConfirm: async () => {
        toast(`Downloading Musictify ${update.version}…`);
        try {
          // On Windows the installer closes the app and starts the new version itself.
          await update.downloadAndInstall();
        } catch (e) {
          toast(`Update failed: ${errorMessage(e)}`, "error");
        }
      },
    });
  } catch (e) {
    if (manual) toast(`Could not check for updates: ${errorMessage(e)}`, "error");
  } finally {
    checking = false;
  }
}
