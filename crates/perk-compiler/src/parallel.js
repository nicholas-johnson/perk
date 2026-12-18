// The marker is parsed after its fragment closes. A late script upgrades
// existing markers too. Leave content readable if another script owns the tag.
if (!customElements.get("perk-arrived")) customElements.define("perk-arrived", class extends HTMLElement {
  connectedCallback() {
    const part = this.previousElementSibling;
    const id = part?.dataset.perkChunk;
    if (this.parentNode !== document.body || !/^\d+$/.test(id)) return;
    const slot = document.querySelector('template[data-perk-slot="' + id + '"]');
    if (slot) {
      // A delayed script must not interrupt a user already editing the fallback.
      if (!part.contains(document.activeElement)) {
        const nodes = document.createDocumentFragment();
        while (part.firstChild) nodes.append(part.firstChild);
        slot.replaceWith(nodes);
        part.remove();
      } else slot.remove();
    }
    this.remove();
  }
});
