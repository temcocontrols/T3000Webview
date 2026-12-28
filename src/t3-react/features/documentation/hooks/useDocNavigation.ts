/**
 * Documentation navigation state.
 *
 * Doc ids are docs-relative and carry their guide: `standard/...` or `developer/...`.
 * The URL mirrors the id: `/t3000/documentation/standard/getting-started/overview`.
 */
import { useState, useCallback, useEffect } from 'react';
import { useNavigate, useLocation } from 'react-router-dom';
import {
  findNavEntry,
  guideInfo,
  guideOfPath,
  sectionsOfGuide,
  type DocGuideId,
} from '../utils/docNav';

const LAST_GUIDE_KEY = 't3.docs.guide';

/** Sections open on arrival: the section of the page, plus the first section of the guide. */
function initialExpanded(path: string): Set<string> {
  const first = sectionsOfGuide(guideOfPath(path))[0]?.title;
  const entry = findNavEntry(path);
  return new Set([first, entry?.section.title].filter((t): t is string => !!t));
}

function storedGuide(): DocGuideId | null {
  try {
    const v = window.localStorage.getItem(LAST_GUIDE_KEY);
    return v === 'standard' || v === 'developer' ? v : null;
  } catch {
    return null;
  }
}

function pathFromLocation(pathname: string, fallback: string): string {
  const match = pathname.match(/\/t3000\/documentation\/?(.*)$/);
  const rest = match?.[1]?.replace(/\/+$/, '') ?? '';
  if (!rest) return fallback;
  // a doc id always starts with its guide; a bare path belongs to the standard guide
  return rest.startsWith('standard/') || rest.startsWith('developer/') ? rest : `standard/${rest}`;
}

export function useDocNavigation() {
  const navigate = useNavigate();
  const location = useLocation();

  const initial = pathFromLocation(location.pathname, guideInfo(storedGuide() ?? 'standard').home);
  const [currentPath, setCurrentPath] = useState<string>(initial);
  const [expandedSections, setExpandedSections] = useState<Set<string>>(() => initialExpanded(initial));

  // URL → state: keep the guide's first section open and open the section the page lives in.
  useEffect(() => {
    const path = pathFromLocation(location.pathname, guideInfo(storedGuide() ?? 'standard').home);
    setCurrentPath(path);
    setExpandedSections((prev) => {
      const next = new Set(prev);
      const first = sectionsOfGuide(guideOfPath(path))[0]?.title;
      if (first) next.add(first);
      const entry = findNavEntry(path);
      if (entry) next.add(entry.section.title);
      return next;
    });
  }, [location.pathname]);

  const navigateToDoc = useCallback(
    (path: string) => {
      if (!path) {
        navigate('/t3000/documentation');
        return;
      }
      setCurrentPath(path);
      navigate(`/t3000/documentation/${path}`);
    },
    [navigate],
  );

  const guide = guideOfPath(currentPath);

  /** Switch the guide and open its landing page (the dashboard of that guide). */
  const switchGuide = useCallback(
    (next: DocGuideId) => {
      try {
        window.localStorage.setItem(LAST_GUIDE_KEY, next);
      } catch {
        /* private mode — the switch still works for this session */
      }
      const info = guideInfo(next);
      navigateToDoc(info.home);
    },
    [navigateToDoc],
  );

  const toggleSection = useCallback((sectionTitle: string) => {
    setExpandedSections((prev) => {
      const next = new Set(prev);
      if (next.has(sectionTitle)) next.delete(sectionTitle);
      else next.add(sectionTitle);
      return next;
    });
  }, []);

  return {
    currentPath,
    guide,
    guideInfo: guideInfo(guide),
    expandedSections,
    navigateToDoc,
    switchGuide,
    toggleSection,
  };
}
