export function mount({ root, signal }) {
  const button = root.querySelector("button");
  const replies = root.querySelector("#replies");
  button.hidden = false;
  button.addEventListener("click", () => {
    replies.hidden = !replies.hidden;
    button.textContent = replies.hidden ? "Show replies" : "Hide replies";
    button.setAttribute("aria-expanded", String(!replies.hidden));
  }, { signal });
  return () => { button.hidden = true; };
}
