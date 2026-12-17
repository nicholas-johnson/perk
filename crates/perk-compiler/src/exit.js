function remove(node) {
  if (node.nodeType !== 1 || !node.animate || matchMedia("(prefers-reduced-motion: reduce)").matches) return node.remove();
  const exits = node.dataset.perkOut ? [node] : node.querySelectorAll("[data-perk-out]");
  for (const el of exits) {
    if (el.parentElement?.closest("[data-perk-leaving]")) continue;
    const {top, left, width, height} = el.getBoundingClientRect();
    // Retire handlers and IDs before moving the inert element out of its list.
    for (const item of [el, ...el.querySelectorAll("[id],[data-perk-on],[form]")]) {
      for (const attr of ["id","data-perk-on","form"]) item.removeAttribute(attr);
    }
    el.inert = true;
    el.dataset.perkLeaving = "";
    Object.assign(el.style, {position:"fixed", top:top+"px", left:left+"px", width:width+"px", height:height+"px", margin:"0", pointerEvents:"none"});
    document.body.append(el);
    const to = {opacity:0};
    if (el.dataset.perkOut === "fly") to.transform = "translateY(.5rem)";
    const done = () => el.remove();
    el.animate([{}, to], 160).finished.then(done, done);
  }
  if (!node.dataset.perkOut) node.remove();
}
