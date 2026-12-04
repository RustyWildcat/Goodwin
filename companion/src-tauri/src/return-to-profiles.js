function installProfileNavigation(launcher) {
  if (/^\/profiles\/?$/.test(location.pathname)) {
    location.replace(launcher);
    return;
  }
  window.addEventListener("click", event => {
    const link = event.composedPath().find(node => node instanceof HTMLAnchorElement);
    if (!link || link.origin !== location.origin || !/^\/profiles\/?$/.test(link.pathname)) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    location.replace(launcher);
  }, true);
}
