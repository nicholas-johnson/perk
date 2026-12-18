// A retained region owns one mount, independently of the page's effects.
// A later entry module may register the same key with a fresh closure.
export function layoutMount(lookup) {
  return (key, mount) => {
    const region = lookup(key);
    if (region.dispose) return;
    const controller = new AbortController();
    const { signal } = controller;
    let cleanup;
    function finish() {
      if (typeof cleanup === "function") {
        try { cleanup(); } catch (error) { queueMicrotask(() => { throw error; }); }
      }
    }
    function dispose() {
      if (signal.aborted) return;
      controller.abort();
      finish();
    }
    region.dispose = dispose;
    addEventListener("pagehide", event => {
      if (!event.persisted) dispose();
    }, { signal });
    try {
      cleanup = mount({ root: region.node, cache: region.cache, signal });
      // A mount can synchronously clear navigation.
      if (signal.aborted) finish();
    } catch (error) {
      dispose();
      delete region.dispose;
      throw error;
    }
  };
}
