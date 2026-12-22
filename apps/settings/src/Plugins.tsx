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

/** ArgentFast and programs from the computer, opened from here or the launcher. */
export function Plugins({ t }: { t: Texts }) {
  const [plugins, setPlugins] = useState<Plugin[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [asking, setAsking] = useState<string | null>(null);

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
      setError(words[String(reason)] ?? t.pluginErrorGeneric);
    } finally {
      await reload().catch(() => {});
      setBusy(null);
    }
  };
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
        <div className="plugin-actions">
          {fast && fastReady ? <button type="button" className="tonal-button" disabled={busy !== null}
            onClick={() => { void run("fast", () => invoke("open_plugin", { id: fast.id })); }}>{t.pluginsOpen}</button> : null}
          {!fastReady || fastNewer ? <button type="button" className="tonal-button" disabled={busy !== null}
            onClick={() => { void installFast(); }}>
            {busy === "fast" ? t.pluginsWorking : fastNewer ? `${t.pluginsUpdate} ${fast?.latest}` : t.pluginsInstall}
          </button> : null}
        </div>
      </div>
    </Card>
    <Card id="plugins-add" title={t.pluginsAdd}>
      <div className="plugins-add">
        <p className="google-fonts-hint">{t.pluginsHint}</p>
        <button type="button" className="tonal-button" disabled={busy !== null}
          onClick={() => { void run("program", () => invoke("add_plugin_program", { filter: t.pluginsProgram })); }}>
          {t.pluginsProgram}
        </button>
        {error ? <p className="google-fonts-error" role="alert">{error}</p> : null}
      </div>
    </Card>
    <Card id="plugins-list" title={t.pluginsMine}>
      <div className="plugins-list">
        {plugins.every(isFast) ? <p className="google-fonts-hint">{t.pluginsEmpty}</p> : null}
        {plugins.filter((p) => !isFast(p)).map((p) => {
          const installed = p.path !== "";
          const newer = p.github && installed && p.latest !== "" && p.latest !== p.version;
          return <div key={p.id} className="plugin">
            <span className="plugin-mark" aria-hidden="true">{p.name.slice(0, 1).toUpperCase()}</span>
            <span className="plugin-text">
              <strong>{p.name}{p.version ? <em>{p.version}</em> : null}</strong>
              <small>{p.description}</small>
            </span>
            <span className="plugin-actions">
              {asking === p.id ? <>
                <button type="button" className="text-button" disabled={busy !== null}
                  onClick={() => { setAsking(null); void run(p.id, () => invoke("remove_plugin", { id: p.id })); }}>
                  {t.pluginsRemoveSure}
                </button>
                <button type="button" className="tonal-button" onClick={() => setAsking(null)}>{t.pluginsKeep}</button>
              </> : <>
                {installed && !newer ? <button type="button" className="tonal-button" disabled={busy !== null}
                  onClick={() => { void run(p.id, () => invoke("open_plugin", { id: p.id })); }}>{t.pluginsOpen}</button> : null}
                {!installed || newer ? <button type="button" className="tonal-button" disabled={busy !== null}
                  onClick={() => { void run(p.id, () => invoke("install_plugin", { id: p.id })); }}>
                  {busy === p.id ? t.pluginsWorking : newer ? `${t.pluginsUpdate} ${p.latest}` : t.pluginsInstall}
                </button> : null}
                <button type="button" className="text-button" disabled={busy !== null}
                  onClick={() => setAsking(p.id)}>{t.pluginsRemove}</button>
              </>}
            </span>
          </div>;
        })}
      </div>
    </Card>
    <p className="card-note">{t.pluginsSafety}</p>
  </>;
}
