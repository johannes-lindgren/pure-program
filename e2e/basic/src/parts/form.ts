export interface Form {
  name: string;
  age?: number;
}

export const submit = (form: Form): string => form.name;
