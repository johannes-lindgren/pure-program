/** The editor of the playground, which is only loaded there. */
import { closeBrackets, closeBracketsKeymap } from "@codemirror/autocomplete";
import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { javascript } from "@codemirror/lang-javascript";
import { vue } from "@codemirror/lang-vue";
import { bracketMatching, indentOnInput, syntaxHighlighting } from "@codemirror/language";
import { setDiagnostics, type Diagnostic } from "@codemirror/lint";
import { EditorState, type Text } from "@codemirror/state";
import { drawSelection, EditorView, keymap, lineNumbers } from "@codemirror/view";
import { classHighlighter } from "@lezer/highlight";
import type { Problem } from "./checker.ts";

export interface Editor {
  /** Shows another file, with a history of its own. */
  open(name: string): void;
  /** Starts again with other files. */
  replace(files: Readonly<Record<string, string>>): void;
  show(problems: readonly Problem[]): void;
  goTo(problem: Problem): void;
}

const positionOf = (text: Text, line: number, column: number): number => {
  const { from, to } = text.line(Math.min(line, text.lines));
  return Math.min(from + column - 1, to);
};

export const createEditor = (parent: HTMLElement, onChange: (name: string, text: string) => void): Editor => {
  let current = "";
  let states = new Map<string, EditorState>();
  let problems: readonly Problem[] = [];

  const extensions = [
    lineNumbers(),
    history(),
    drawSelection(),
    indentOnInput(),
    bracketMatching(),
    closeBrackets(),
    syntaxHighlighting(classHighlighter),
    // Tab leaves the editor, so that the page works with a keyboard.
    keymap.of([...closeBracketsKeymap, ...defaultKeymap, ...historyKeymap]),
    EditorView.contentAttributes.of({ "aria-label": "Code" }),
    EditorView.updateListener.of((update) => {
      if (update.docChanged) onChange(current, update.state.doc.toString());
    }),
  ];
  const languageOf = (name: string) => (name.endsWith(".vue") ? vue() : javascript({ typescript: true }));
  const view = new EditorView({ parent });

  const mark = (): void => {
    const { doc } = view.state;
    const diagnostics = problems
      .filter(({ file }) => file === current)
      .map(({ rule, message, line, column, endLine, endColumn }): Diagnostic => {
        const from = positionOf(doc, line, column);
        return { from, to: Math.max(from, positionOf(doc, endLine, endColumn)), severity: "error", source: rule, message };
      });
    view.dispatch(setDiagnostics(view.state, diagnostics));
  };
  const open = (name: string): void => {
    if (states.has(current)) states.set(current, view.state);
    current = name;
    view.setState(states.get(name)!);
    mark();
  };

  return {
    open,
    replace: (files) => {
      states = new Map(Object.entries(files).map(([name, doc]) => [name, EditorState.create({ doc, extensions: [languageOf(name), extensions] })]));
      problems = [];
      current = "";
    },
    show: (found) => {
      problems = found;
      mark();
    },
    goTo: (problem) => {
      if (problem.file !== undefined && problem.file !== current) open(problem.file);
      view.dispatch({ selection: { anchor: positionOf(view.state.doc, problem.line, problem.column) }, scrollIntoView: true });
      view.focus();
    },
  };
};
