/**
 * Attach the local API secret to requests for the device API.
 *
 * The API refuses device writes (`/api/t3_device`) and native calls
 * (`/api/t3000/ffi/call`) that lack the `Authorization` header (see
 * `api/src/auth.rs`). Many callers use `fetch` or axios directly, so the header
 * is added here once for both transports. An Authorization header a caller set
 * itself is left alone.
 */

const API_PORT = "9103";
const PROTECTED_PATHS = ["/api/t3_device", "/api/t3000/ffi/call"];
const LOCAL_HOSTS = ["localhost", "127.0.0.1"];

const apiSecret = (): string => process.env.LOCAL_API_SECRET_KEY || "secret";

const needsApiSecret = (input: string | URL): boolean => {
  let url: URL;
  try {
    url = new URL(String(input), window.location.href);
  } catch {
    return false;
  }
  const sameHost =
    url.hostname === window.location.hostname || LOCAL_HOSTS.includes(url.hostname);
  return (
    sameHost &&
    url.port === API_PORT &&
    PROTECTED_PATHS.some((p) => url.pathname === p || url.pathname.startsWith(`${p}/`))
  );
};

const patchFetch = () => {
  const originalFetch = window.fetch.bind(window);
  window.fetch = (input: RequestInfo | URL, init?: RequestInit) => {
    const url = input instanceof Request ? input.url : input;
    if (!needsApiSecret(url)) {
      return originalFetch(input, init);
    }
    const headers = new Headers(init?.headers ?? (input instanceof Request ? input.headers : undefined));
    if (!headers.has("Authorization")) {
      headers.set("Authorization", apiSecret());
    }
    return originalFetch(input, { ...init, headers });
  };
};

const patchXhr = () => {
  const urls = new WeakMap<XMLHttpRequest, string | URL>();
  const authorized = new WeakSet<XMLHttpRequest>();
  const { open, setRequestHeader, send } = XMLHttpRequest.prototype;

  XMLHttpRequest.prototype.open = function (
    this: XMLHttpRequest,
    method: string,
    url: string | URL,
    ...rest: unknown[]
  ) {
    urls.set(this, url);
    authorized.delete(this);
    return (open as (...args: unknown[]) => void).call(this, method, url, ...rest);
  } as typeof XMLHttpRequest.prototype.open;

  XMLHttpRequest.prototype.setRequestHeader = function (
    this: XMLHttpRequest,
    name: string,
    value: string
  ) {
    if (name.toLowerCase() === "authorization") {
      authorized.add(this);
    }
    return setRequestHeader.call(this, name, value);
  };

  XMLHttpRequest.prototype.send = function (
    this: XMLHttpRequest,
    body?: Document | XMLHttpRequestBodyInit | null
  ) {
    const url = urls.get(this);
    if (url !== undefined && !authorized.has(this) && needsApiSecret(url)) {
      setRequestHeader.call(this, "Authorization", apiSecret());
    }
    return send.call(this, body);
  };
};

export default () => {
  if (typeof window === "undefined") {
    return;
  }
  patchFetch();
  patchXhr();
};
