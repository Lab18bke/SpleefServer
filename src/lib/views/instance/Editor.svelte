<script lang="ts">
  import { untrack } from "svelte";
  import { EditorState, type Extension } from "@codemirror/state";
  import { EditorView, keymap, lineNumbers, highlightActiveLine, highlightActiveLineGutter, drawSelection, highlightSpecialChars } from "@codemirror/view";
  import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
  import { searchKeymap, highlightSelectionMatches } from "@codemirror/search";
  import { HighlightStyle, StreamLanguage, syntaxHighlighting, bracketMatching, indentOnInput } from "@codemirror/language";
  import { json } from "@codemirror/lang-json";
  import { yaml } from "@codemirror/lang-yaml";
  import { properties } from "@codemirror/legacy-modes/mode/properties";
  import { toml } from "@codemirror/legacy-modes/mode/toml";
  import { shell } from "@codemirror/legacy-modes/mode/shell";
  import { tags } from "@lezer/highlight";

  interface Props {
    content: string;
    fileName: string;
    onchange: (value: string) => void;
    onsave: () => void;
  }

  let { content, fileName, onchange, onsave }: Props = $props();
  let host: HTMLDivElement | undefined = $state();
  let view: EditorView | null = null;

  const highlight = HighlightStyle.define([
    { tag: [tags.keyword, tags.definitionKeyword], color: "#ff79c6" },
    { tag: [tags.propertyName, tags.definition(tags.propertyName), tags.attributeName], color: "#7fe7ff" },
    { tag: [tags.string, tags.special(tags.string)], color: "#b9f45c" },
    { tag: [tags.number, tags.bool, tags.null, tags.atom], color: "#ffd166" },
    { tag: [tags.comment, tags.lineComment, tags.blockComment], color: "#6f7a6f", fontStyle: "italic" },
    { tag: [tags.operator, tags.punctuation, tags.separator], color: "#a0a0a0" },
    { tag: [tags.heading, tags.typeName, tags.className], color: "#ffaa00" },
    { tag: tags.variableName, color: "#e6e6e6" },
    { tag: tags.invalid, color: "#ff5555" },
  ]);

  const theme = EditorView.theme(
    {
      "&": { height: "100%", backgroundColor: "transparent", color: "#e8e8e8", fontSize: "13px" },
      ".cm-scroller": { fontFamily: "var(--font-mono)", lineHeight: "1.6" },
      ".cm-content": { caretColor: "#ffffff", padding: "8px 0" },
      ".cm-cursor, .cm-dropCursor": { borderLeftColor: "#ffffff", borderLeftWidth: "2px" },
      "&.cm-focused .cm-selectionBackground, .cm-selectionBackground, ::selection": { backgroundColor: "rgba(124, 189, 59, 0.35) !important" },
      ".cm-gutters": { backgroundColor: "rgba(0,0,0,0.35)", color: "#5e5e5e", border: "none", borderRight: "2px solid #000" },
      ".cm-activeLineGutter": { backgroundColor: "rgba(255,255,255,0.06)", color: "#d0d0d0" },
      ".cm-activeLine": { backgroundColor: "rgba(255,255,255,0.035)" },
      ".cm-matchingBracket": { backgroundColor: "rgba(255,255,85,0.18)", outline: "1px solid rgba(255,255,85,0.5)" },
      ".cm-selectionMatch": { backgroundColor: "rgba(127,231,255,0.15)" },
      ".cm-panels": { backgroundColor: "#141414", color: "#e0e0e0", borderTop: "2px solid #000" },
      ".cm-panels input, .cm-panels button": { fontFamily: "var(--font-ui)" },
      ".cm-searchMatch": { backgroundColor: "rgba(255,170,0,0.3)" },
    },
    { dark: true },
  );

  function languageFor(name: string): Extension {
    const lowered = name.toLowerCase();
    const extension = lowered.includes(".") ? lowered.slice(lowered.lastIndexOf(".") + 1) : "";
    switch (extension) {
      case "json":
      case "json5":
      case "jsonc":
      case "mcmeta":
        return json();
      case "yml":
      case "yaml":
        return yaml();
      case "properties":
      case "cfg":
      case "conf":
      case "ini":
      case "lang":
      case "txt":
        return StreamLanguage.define(properties);
      case "toml":
        return StreamLanguage.define(toml);
      case "sh":
      case "bat":
      case "cmd":
        return StreamLanguage.define(shell);
      default:
        return [];
    }
  }

  $effect(() => {
    if (!host) return;
    const initial = untrack(() => ({ doc: content, name: fileName }));
    const state = EditorState.create({
      doc: initial.doc,
      extensions: [
        lineNumbers(),
        highlightActiveLineGutter(),
        highlightSpecialChars(),
        history(),
        drawSelection(),
        indentOnInput(),
        bracketMatching(),
        highlightActiveLine(),
        highlightSelectionMatches(),
        syntaxHighlighting(highlight),
        languageFor(initial.name),
        theme,
        EditorState.tabSize.of(2),
        keymap.of([
          {
            key: "Mod-s",
            preventDefault: true,
            run: () => {
              onsave();
              return true;
            },
          },
          ...defaultKeymap,
          ...historyKeymap,
          ...searchKeymap,
          indentWithTab,
        ]),
        EditorView.updateListener.of((update) => {
          if (update.docChanged) onchange(update.state.doc.toString());
        }),
      ],
    });
    view = new EditorView({ state, parent: host });
    view.focus();
    return () => {
      view?.destroy();
      view = null;
    };
  });

  export function replace(next: string) {
    if (!view) return;
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: next } });
  }
</script>

<div class="editor selectable" bind:this={host}></div>

<style>
  .editor {
    height: 100%;
    min-height: 0;
    overflow: hidden;
  }
</style>
