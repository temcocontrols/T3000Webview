import { Cookies } from "quasar";
import ky from "ky";

// Create a live API client with authentication headers
export const liveApi = ky.create({
  prefixUrl: process.env.API_URL, // Set the API URL from environment variables
  headers: { auth: Cookies.get("token") }, // Set the authentication header with the token from cookies
  hooks: {
    beforeRequest: [
      (request) => {
        request.headers.set("auth", Cookies.get("token")); // Set the authentication header again before each request
      },
    ],
    afterResponse: [
      (request) => {
        if (request.status === 401) {
          Cookies.remove("token"); // Remove the token from cookies if the response status is 401 (Unauthorized)
        }
      },
    ],
  },
});

// The local API key is configured on the API server at runtime and entered by
// the operator into this browser. It must never be compiled into the bundle,
// since the bundle is served to anyone who can reach the API port.
export const LOCAL_API_KEY_STORAGE = "localApiKey";

export function getLocalApiKey() {
  try {
    return window.localStorage.getItem(LOCAL_API_KEY_STORAGE) || undefined;
  } catch {
    return undefined;
  }
}

// Create a local API client authenticated with the operator's key
export const localApi = ky.create({
  prefixUrl: process.env.LOCAL_API_URL, // Set the local API URL from environment variables
  hooks: {
    beforeRequest: [
      (request) => {
        const key = getLocalApiKey();
        if (key) {
          request.headers.set("Authorization", key);
        }
      },
    ],
    afterResponse: [
      (request) => {
        if (request.status === 401) {
          Cookies.remove("Authorization"); // Remove the authorization header from cookies if the response status is 401 (Unauthorized)
        }
      },
    ],
  },
});
