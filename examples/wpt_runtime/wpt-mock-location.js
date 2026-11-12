// WPT Location mock.
// Exposes globalThis.__wpt_mocks.location with install/set(apply) so runners
// can update the document URL at multiple points (initial, per-file,
// after testharness reload).

(function () {
  var G = typeof globalThis !== "undefined" ? globalThis : self;
  if (!G) return;

  G.__wpt_mocks = G.__wpt_mocks || {};

  function toUrl(url) {
    if (!url) return null;
    try {
      if (typeof url === "string") return new URL(url);
      // Assume URL-like object
      return new URL(String(url.href || url));
    } catch (e) {
      return null;
    }
  }

  function set(url, opts) {
    var u = toUrl(url);
    if (!u) return;

    var origin = u.origin;
    var location = {
      href: u.href,
      origin: origin,
      protocol: u.protocol,
      host: u.host,
      hostname: u.hostname,
      port: u.port,
      pathname: u.pathname || "/",
      search: u.search || "",
      hash: u.hash || "",
      toString: function () {
        return this.href;
      },
    };

    try {
      G.location = location;
    } catch (e) {}
    try {
      G.self.location = location;
    } catch (e) {}
    try {
      G.window.location = location;
    } catch (e) {}

    // Client URL/origin used by fetch harness for referrer and CORS checks.
    // For https origins keep scheme/port as provided.
    var clientUrl = u.href;
    var clientOrigin = origin;
    try {
      G.__wptClientUrl = clientUrl;
      G.__wptClientOrigin = clientOrigin;
    } catch (e) {}

    // Derived host/origin globals commonly provided by get-host-info.sub.js.
    var host = u.hostname || "";
    var port = u.port || (u.protocol === "https:" ? "443" : "80");
    var portElided = port === "80" || port === "443" ? "" : ":" + port;
    var httpScheme = "http:";
    var httpsScheme = "https:";

    function withPort(scheme, h) {
      return scheme + "//" + h + portElided;
    }

    var remoteHost =
      host.indexOf("www1.") === 0 ? host : host ? "www1." + host : host;
    var notSameSiteHost =
      host.indexOf("not.") === 0 ? host : host ? "not." + host : host;

    try {
      G.HTTP_PORT = port;
      G.HTTPS_PORT = u.protocol === "https:" ? port : "8443";
      G.HTTP_ORIGIN = withPort(httpScheme, host);
      G.HTTPS_ORIGIN =
        httpsScheme +
        "//" +
        host +
        (G.HTTPS_PORT === "443" ? "" : ":" + G.HTTPS_PORT);
      G.HTTP_REMOTE_ORIGIN = withPort(httpScheme, remoteHost);
      G.HTTP_NOTSAMESITE_ORIGIN = withPort(httpScheme, notSameSiteHost);
      G.HTTP_NOTSAMESITE_ORIGIN_DOMAIN = G.HTTP_NOTSAMESITE_ORIGIN;
      G.REMOTE_ORIGIN = G.HTTP_REMOTE_ORIGIN;
      G.NOTSAMESITE_ORIGIN = G.HTTP_NOTSAMESITE_ORIGIN;
      G.ORIGIN = clientOrigin;
    } catch (e) {}

    return location;
  }

  function install(opts) {
    // No-op initializer; kept for API symmetry and future extension.
    if (opts && opts.url) set(opts.url, opts);
    return G.__wpt_mocks.location;
  }

  G.__wpt_mocks.location = G.__wpt_mocks.location || {};
  G.__wpt_mocks.location.install = install;
  G.__wpt_mocks.location.set = set;
  G.__wpt_mocks.location.apply = set;
})();
