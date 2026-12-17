// The closing marker connects after the parser has finished the preceding fragment.
// Late upgrades also work when the script loads after the response has completed.
customElements.define("perk-arrived", class extends HTMLElement {
  connectedCallback() {
    const part = this.previousElementSibling;
    const id = part?.dataset.perkChunk;
    if (!/^\d+$/.test(id)) return;
    const slot = document.querySelector('template[data-perk-slot="' + id + '"]');
    if (slot) {
      slot.replaceWith(...part.childNodes);
      part.remove();
    }
    this.remove();
  }
});
