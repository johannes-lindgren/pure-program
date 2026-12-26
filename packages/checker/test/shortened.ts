/** Leaves out what each error of `pure-modules` says, so that tests are about the rest. */
export const shortened = (message: string): string =>
  message
    .replace(/ Importing a file should only define things\. Move (?:this|that code) into a function, and call it where it is needed\./, "")
    .replace(/ Import it in the file that starts the program instead, or accept it in the config: add `\{ path: .*? \}` to `allow` of `pure-modules`\./, "")
    .replace("Importing this file also ", "")
    .replace("This runs as soon as the file is imported, and it ", "")
    .replace(" runs as soon as this file is imported, and it ", " ");
