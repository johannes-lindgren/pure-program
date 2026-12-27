export interface Todo {
  readonly id: number;
  readonly text: string;
  readonly done: boolean;
}

export type Action = { type: "add"; text: string } | { type: "toggle"; id: number };

export const reducer = (todos: readonly Todo[], action: Action): readonly Todo[] => {
  switch (action.type) {
    case "add":
      return [...todos, { id: todos.length + 1, text: action.text, done: false }];
    case "toggle":
      return todos.map((todo) => (todo.id === action.id ? { ...todo, done: !todo.done } : todo));
  }
};

export const parseTodos = (text: string): readonly Todo[] =>
  text.split(",").map((part, index) => ({ id: index + 1, text: part.trim(), done: false }));

/** Open ones first, then by name. Sorts a copy, so it is pure. */
export const sortTodos = (todos: readonly Todo[]): readonly Todo[] =>
  [...todos].sort((a, b) => (a.done ? 1 : 0) - (b.done ? 1 : 0) || a.text.localeCompare(b.text));
