// Only a change notification crosses tabs. Credentials stay in the HttpOnly cookie.
export function mount({signal}) {
  // A frozen history entry can miss a broadcast. Revalidate before showing it.
  if (document.documentElement.hidden) {
    location.replace(location.pathname + location.search);
    return;
  }
  if (!("BroadcastChannel" in window)) return;
  const tabs = new BroadcastChannel("perk-account-demo");
  tabs.onmessage = () => {
    document.documentElement.hidden = true;
    location.replace("/");
  };
  const logout = document.querySelector('form[action="/logout"]');
  let leaving = false;
  if (logout) {
    // A plain POST navigates away. Enhanced forms also report errors and
    // cancellations, so wait for their confirmed redirect.
    logout.addEventListener("submit", () => {
      leaving = !logout.hasAttribute("data-perk-enhance");
    }, {signal});
    logout.addEventListener("perk:result", event => {
      if (event.detail.type === "redirect") tabs.postMessage("logout");
    }, {signal});
  }
  return () => {
    document.documentElement.hidden = true;
    if (leaving) tabs.postMessage("logout");
    tabs.close();
  };
}
