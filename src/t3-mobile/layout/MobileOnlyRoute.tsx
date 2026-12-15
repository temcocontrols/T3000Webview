/**
 * MobileOnlyRoute - a route that exists for phones only.
 *
 * The phone-only screens (More, point, range) have no desktop equivalent; the
 * desktop already edits points inline. Rather than render a phone layout inside
 * the desktop chrome, a wide screen is sent back to the list it came from.
 */

import React from 'react';
import { Navigate } from 'react-router-dom';
import { useResponsive } from '@t3-shared/core/hooks/useResponsive';

export interface MobileOnlyRouteProps {
  /** Where a wide screen goes instead. */
  to: string;
  children: React.ReactNode;
}

export const MobileOnlyRoute: React.FC<MobileOnlyRouteProps> = ({ to, children }) => {
  const { isMobile } = useResponsive();
  return isMobile ? <>{children}</> : <Navigate to={to} replace />;
};
