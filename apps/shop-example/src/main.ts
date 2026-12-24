import { checkout, sendNote } from "./checkout.js";

const output = document.querySelector("output")!;
document.querySelector("form")!.addEventListener("submit", (event) => {
  event.preventDefault();
  void checkout(["apple", "pear"]).then((text) => {
    output.textContent = text;
    sendNote({ text });
  });
});
