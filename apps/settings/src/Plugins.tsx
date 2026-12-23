import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Card } from "./controls";
import type { Texts } from "./i18n";

/** Mirrors `argentwin_shell::plugins::Plugin`. */
export interface Plugin {
  id: string; name: string; description: string; github: boolean;
  version: string; latest: string; path: string;
}

/** The companion optimizer, downloaded from inside the app. */
const ARGENTFAST = "AgusOwner/ArgentFast";

/** The companion programs, opened from here or the launcher. */
export function Plugins({ t }: { t: Texts }) {
  const [plugins, setPlugins] = useState<Plugin[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<{ key: string; text: string } | null>(null);
  // What the license includes: 2 unlocks ArgentFast, 3 ArgentBoost.
  const [plan, setPlan] = useState(1);
  useEffect(() => {
    invoke<number | null>("license_plan").then((value) => setPlan(value ?? 1)).catch(() => {});
  }, []);

  const [wallpaper, setWallpaper] = useState(false);
  const checkWallpaper = () => invoke<boolean | null>("wallpaper_installed")
    .then((value) => setWallpaper(value === true)).catch(() => {});
  useEffect(() => { void checkWallpaper(); }, []);

  const reload = () => invoke<Plugin[] | null>("list_plugins").then((list) => setPlugins(list ?? []));
  useEffect(() => {
    reload()
      .then(() => invoke<Plugin[] | null>("refresh_plugins"))
      .then((list) => { if (list) setPlugins(list); })
      .catch(() => {});
  }, []);

  const words: Record<string, string> = {
    no_release: t.pluginErrorNoRelease, no_program: t.pluginErrorNoProgram,
    bad_download: t.pluginErrorDownload, in_use: t.pluginErrorInUse,
    not_installed: t.pluginErrorNotInstalled, not_a_program: t.pluginErrorNoProgram,
  };
  const run = async (key: string, action: () => Promise<unknown>) => {
    setBusy(key);
    setError(null);
    try {
      await action();
    } catch (reason) {
      // Never the raw message: it can carry the download address.
      setError({ key, text: words[String(reason)] ?? t.pluginErrorGeneric });
    } finally {
      await reload().catch(() => {});
      setBusy(null);
    }
  };
  const errorOf = (key: string) => error?.key === key
    ? <p className="google-fonts-error" role="alert">{error.text}</p> : null;
  const isFast = (p: Plugin) => p.id.toLowerCase() === ARGENTFAST.toLowerCase();
  const fast = plugins.find(isFast);
  const fastReady = !!fast && fast.path !== "";
  const fastNewer = !!fast && fastReady && fast.latest !== "" && fast.latest !== fast.version;
  const installFast = () => run("fast", async () => {
    const plugin = fast ?? await invoke<Plugin>("add_plugin_repository", { repository: ARGENTFAST });
    await invoke("install_plugin", { id: plugin.id });
  });

  return <>
    <Card id="plugins-fast" title="ArgentFast">
      <div className="plugins-add">
        <p className="google-fonts-hint">{t.pluginsFast}</p>
        {plan < 2 ? <div className="plugin-actions">
          <button type="button" className="tonal-button" disabled>{t.pluginsLocked}</button>
        </div> : <div className="plugin-actions">
          {fast && fastReady ? <button type="button" className="tonal-button" disabled={busy !== null}
            onClick={() => { void run("fast", () => invoke("open_plugin", { id: fast.id })); }}>{t.pluginsOpen}</button> : null}
          {!fastReady || fastNewer ? <button type="button" className="tonal-button" disabled={busy !== null}
            onClick={() => { void installFast(); }}>
            {busy === "fast" ? t.pluginsWorking : fastNewer ? `${t.pluginsUpdate} ${fast?.latest}` : t.pluginsInstall}
          </button> : null}
        </div>}
        {errorOf("fast")}
      </div>
    </Card>
    <Card id="plugins-exe" title="ArgentBoost">
      <div className="plugins-add">
        <p className="google-fonts-hint">{t.pluginsExe}</p>
        <div className="plugin-actions">
          {plan < 3 ? <button type="button" className="tonal-button" disabled>{t.pluginsLocked}</button>
            : <button type="button" className="tonal-button" disabled={busy !== null}
              onClick={() => { void run("exe", () => invoke("install_optimizer")); }}>
              {busy === "exe" ? t.pluginsWorking : t.pluginsInstall}
            </button>}
        </div>
        {errorOf("exe")}
      </div>
    </Card>
    <Card id="plugins-wallpaper" title="ARGNT Wallpaper">
      <div className="plugins-add">
        <p className="google-fonts-hint">{t.pluginsWallpaper}</p>
        <div className="plugin-actions">
          <button type="button" className="tonal-button" disabled={busy !== null}
            onClick={() => { void run("wallpaper", () => invoke("wallpaper_app")).then(checkWallpaper); }}>
            {busy === "wallpaper" ? t.pluginsWorking : wallpaper ? t.pluginsOpen : t.pluginsInstall}
          </button>
        </div>
        {errorOf("wallpaper")}
      </div>
    </Card>
  </>;
}
