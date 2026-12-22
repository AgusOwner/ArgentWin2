import { useState } from "react";
import { Card, Row } from "./controls";
import type { Config, Patch } from "./config";
import type { Texts } from "./i18n";
import { SHORTCUT_COMMANDS, sameShortcut, shortcutOf, showShortcut } from "./shortcuts";

interface ShortcutKeyProps {
  t: Texts;
  label: string;
  value: string;
  /** Who already has these keys, if anyone. */
  owner: (keys: string) => string | undefined;
  onChange: (keys: string) => void;
}

/** A button that takes the next keys pressed as the shortcut. */
function ShortcutKey({ t, label, value, owner, onChange }: ShortcutKeyProps) {
  const [listening, setListening] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const stop = () => { setListening(false); setProblem(null); };
  return <span className="shortcut">
    {problem ? <span className="shortcut-problem" role="alert">{problem}</span> : null}
    <button type="button" className="shortcut-keys" data-listening={listening} data-set={value !== ""}
      aria-label={`${label}: ${listening ? t.shortcutPress : value ? showShortcut(value) : t.hotkeyNone}`}
      onClick={() => { setListening(true); setProblem(null); }}
      onBlur={stop}
      onKeyDown={(event) => {
        if (!listening) return;
        const plain = !event.ctrlKey && !event.altKey && !event.shiftKey && !event.metaKey;
        // Tab still leaves the button, Escape the capture.
        if (event.key === "Tab" && plain) return;
        event.preventDefault();
        event.stopPropagation();
        if (event.key === "Escape") { stop(); return; }
        if (event.key === "Backspace" && plain) { onChange(""); stop(); return; }
        const pressed = shortcutOf(event);
        if (pressed === "pending") return;
        if (pressed === "typing") { setProblem(t.shortcutInvalid); return; }
        const other = owner(pressed.keys);
        if (other) {
          setProblem(t.shortcutTaken.replace("{name}", other).replace("{keys}", showShortcut(pressed.keys)));
          return;
        }
        onChange(pressed.keys);
        stop();
      }}>
      {listening ? t.shortcutPress : value ? showShortcut(value) : t.hotkeyNone}
    </button>
    <button type="button" className="shortcut-clear" aria-label={`${t.shortcutClear}: ${label}`} title={t.shortcutClear}
      disabled={!value} onClick={() => { onChange(""); stop(); }}>✕</button>
  </span>;
}

/** A shortcut for each of the launcher's commands. */
export function CommandShortcuts({ t, config, change }: { t: Texts; config: Config; change: (patch: Patch<Config>) => void }) {
  const names = t.commandNames as Record<string, string>;
  const shortcuts = config.launcher.shortcuts ?? {};
  const owner = (id: string) => (keys: string) => {
    if (sameShortcut(keys, config.launcher.hotkey)) return t.launcher;
    if (sameShortcut(keys, config.session.hotkey)) return t.session;
    const other = Object.keys(shortcuts).find((k) => k !== id && sameShortcut(keys, shortcuts[k]));
    return other && (names[other] ?? other);
  };
  return <Card id="shortcut-commands" title={t.shortcutsCommands} hint={t.shortcutsHint}>
    {SHORTCUT_COMMANDS.map((id) => <Row key={id} label={names[id]} hint={`${config.launcher.actionPrefix}${id}`}>
      <ShortcutKey t={t} label={names[id]} value={shortcuts[id] ?? ""} owner={owner(id)}
        // Empty, not missing: a patch merges, and the shell drops empty ones.
        onChange={(keys) => change({ launcher: { shortcuts: { [id]: keys } } })} />
    </Row>)}
  </Card>;
}
