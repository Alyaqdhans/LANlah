import * as keep from "lanlah:plugin/keep@0.8.0";
import * as log from "lanlah:plugin/log@0.8.0";
import * as window from "lanlah:plugin/window@0.8.0";

const TEXTS = {
  en: { hello: "Hello", counted: "Pressed so far", press: "Press" },
  ar: { hello: "أهلًا", counted: "عدد الضغطات", press: "اضغط" },
};

/** The texts in the user's language. */
function texts() {
  return TEXTS[window.language()] ?? TEXTS.en;
}

function count() {
  const kept = keep.get("count");
  return kept ? Number(new TextDecoder().decode(kept)) : 0;
}

/** What the plugin does. */
export const guest = {
  /** Runs first. If it throws an error, the plugin doesn't start. */
  start() {
    log.write("info", "it runs");
  },
  /** Something from `hears` in plugin.toml has happened. */
  hear(_event) {},
  /** The user has pressed something or used a command. */
  act(deed) {
    if (deed.name === "hello") {
      window.say(`${texts().hello} ${deed.value ?? ""}`, "good");
    } else if (deed.name === "open") {
      window.open("counter");
    } else if (deed.name === "press") {
      keep.set("count", new TextEncoder().encode(String(count() + 1)));
    }
  },
};

/** What it shows. LANlah draws it in its own style. */
export const panels = {
  draw(_name) {
    const { counted, press } = texts();
    return {
      parts: [
        { tag: "heading", val: String(count()) },
        { tag: "text", val: { text: counted, tone: "quiet" } },
        { tag: "button", val: { name: "press", label: press, isMain: true, isPossible: true } },
      ],
      // Their numbers, from top to bottom.
      top: Uint32Array.of(0, 1, 2),
    };
  },
};
