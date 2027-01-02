// Passes Google's answer to the page that asked (src/google.ts), which checks
// it asked for this one, and leaves none of it in the address bar.
const answer = location.hash.slice(1) || location.search.slice(1);
history.replaceState(null, '', location.pathname);
new BroadcastChannel('takt-google').postMessage(answer);
setTimeout(() => window.close(), 100);
