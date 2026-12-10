/**
 * Auth Store — who is operating this view, and what they may do.
 *
 * There is no login in the React app. The cloud sign-in flow (a WebSocket
 * hand-off where `/api/login` opens a browser page) belongs to the legacy Vue
 * tree and is still served from `t3-vue/pages/LoginPage.vue`. This view runs
 * inside T3000 as a single-operator local UI and only calls the device API, so
 * the store models an operator, not a session:
 *
 *   - `setUser` is the only way `user` becomes non-null (device USERS table),
 *   - `logout` just clears the local state,
 *   - permissions are pure checks against whatever `user` was set.
 *
 * A `token` field is kept for compatibility with the persisted shape; nothing
 * in this app issues or validates one.
 */

import { create } from 'zustand';
import { devtools, persist } from 'zustand/middleware';
// TODO(auth): these types belong in '@t3-types/auth' if a real transport is ever
// added. They mirror the User model in src/shared/auth/authService.ts.
export type UserRole = string; // server-defined, e.g. 'admin'
export type Permission = string;
export interface LoginCredentials {
  username: string;
  password: string;
}
export interface User {
  id: string;
  username: string;
  email: string;
  role: UserRole;
  name?: string;
  permissions?: Permission[];
}

export interface AuthState {
  // State
  user: User | null;
  token: string | null;
  isAuthenticated: boolean;
  isLoading: boolean;
  error: string | null;

  // Session
  sessionTimeout: number; // milliseconds
  lastActivity: number | null;

  // The only way `user` changes today.
  //
  // This store used to expose login / refreshToken / validateSession /
  // updateProfile / changePassword, all of which called an `authApi` that threw
  // `Authentication is not available yet.` — a scaffold for a transport that was
  // never built. The React view has no login route and talks only to the device
  // API, so those methods could not succeed and `ProtectedRoute` could not work.
  // They are gone; the operator shown in the header comes from the device's own
  // USERS table, and `logout` only clears this local state.
  setUser: (user: User | null) => void;
  logout: () => Promise<void>;

  // Permissions
  hasPermission: (permission: Permission) => boolean;
  hasRole: (role: UserRole) => boolean;
  canAccessWindow: (windowId: number) => boolean;

  // Session management
  updateActivity: () => void;
  checkSessionTimeout: () => boolean;
  setSessionTimeout: (timeout: number) => void;

  // Utilities
  reset: () => void;
}

const initialState = {
  user: null,
  token: null,
  isAuthenticated: false,
  isLoading: false,
  error: null,
  sessionTimeout: 30 * 60 * 1000, // 30 minutes
  lastActivity: null,
};

export const useAuthStore = create<AuthState>()(
  devtools(
    persist(
      (set, get) => ({
        ...initialState,

        setUser: (user: User | null) => {
          set({
            user,
            isAuthenticated: user !== null,
            lastActivity: user ? Date.now() : null,
            error: null,
          });
        },

        logout: async () => {
          // No server call: this app has no session to end. Clearing the local
          // state is the whole logout.
          set({
            user: null,
            token: null,
            isAuthenticated: false,
            lastActivity: null,
            error: null,
          });
        },

        // Permissions
        hasPermission: (permission: Permission) => {
          const { user } = get();
          if (!user) return false;

          return user.permissions?.includes(permission) ?? false;
        },

        hasRole: (role: UserRole) => {
          const { user } = get();
          if (!user) return false;

          return user.role === role;
        },

        canAccessWindow: (_windowId: number) => {
          const { user } = get();
          if (!user) return false;

          // Admin can access everything
          if (user.role === 'admin') return true;

          // Check window-specific permissions (if implemented)
          // For now, allow all authenticated users
          return true;
        },

        // Session management
        updateActivity: () => {
          set({ lastActivity: Date.now() });
        },

        checkSessionTimeout: () => {
          const { lastActivity, sessionTimeout, isAuthenticated } = get();

          if (!isAuthenticated || !lastActivity) {
            return false;
          }

          const elapsed = Date.now() - lastActivity;

          if (elapsed > sessionTimeout) {
            get().logout();
            return true; // Session timed out
          }

          return false; // Session still valid
        },

        setSessionTimeout: (timeout: number) => {
          set({ sessionTimeout: timeout });
        },

        // Utilities
        reset: () => {
          set({
            user: null,
            token: null,
            isAuthenticated: false,
            lastActivity: null,
            error: null,
          });
        },
      }),
      {
        name: 't3000-auth-store',
        partialize: (state: AuthState) => ({
          user: state.user,
          token: state.token,
          isAuthenticated: state.isAuthenticated,
          sessionTimeout: state.sessionTimeout,
        }),
      }
    ),
    {
      name: 'AuthStore',
    }
  )
);

// Selectors
export const authSelectors = {
  user: (state: AuthState) => state.user,
  isAuthenticated: (state: AuthState) => state.isAuthenticated,
  isLoading: (state: AuthState) => state.isLoading,
  error: (state: AuthState) => state.error,
  userRole: (state: AuthState) => state.user?.role,
  userName: (state: AuthState) => state.user?.username,
};
