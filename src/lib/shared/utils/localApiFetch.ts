// Fetch against the local webview API with the same Authorization header the
// `localApi` client in ./api.js sends; protected routes reject requests without it.
export function localApiFetch(input: RequestInfo | URL, init: RequestInit = {}): Promise<Response> {
  const headers = new Headers(init.headers);
  headers.set('Authorization', process.env.LOCAL_API_SECRET_KEY || 'secret');
  return fetch(input, { ...init, headers });
}
