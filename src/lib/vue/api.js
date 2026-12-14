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

let localApiSecretPromise = null;

// The local service generates its secret per installation and only hands it
// to callers on this machine.
export function getLocalApiSecret() {
  if (!localApiSecretPromise) {
    localApiSecretPromise = fetch(`${process.env.LOCAL_API_URL}/auth/local-token`, { cache: "no-store" })
      .then((res) => (res.ok ? res.json() : Promise.reject(new Error(`HTTP ${res.status}`))))
      .then((body) => body.token)
      .catch((error) => {
        localApiSecretPromise = null;
        throw error;
      });
  }
  return localApiSecretPromise;
}

// Create a local API client with a secret key
export const localApi = ky.create({
  prefixUrl: process.env.LOCAL_API_URL, // Set the local API URL from environment variables
  hooks: {
    beforeRequest: [
      async (request) => {
        request.headers.set("Authorization", await getLocalApiSecret());
      },
    ],
    afterResponse: [
      (request, options, response) => {
        if (response.status === 401) {
          localApiSecretPromise = null;
        }
      },
    ],
  },
});
