import { showHUD, showToast, Toast } from "@raycast/api";
import { call } from "./corral";

export default async function ContinueAll() {
  const toast = await showToast(Toast.Style.Animated, "Continuing paused chats…");
  try {
    const r = await call("continue-all", {}, 120000);
    await showHUD(r.continued ? `Continued ${r.continued} chat${r.continued === 1 ? "" : "s"}` : "Nothing was paused");
  } catch (e) {
    toast.style = Toast.Style.Failure;
    toast.title = (e as Error).message;
  }
}
