import { createRootRoute, createRoute, createRouter } from "@tanstack/react-router";
import { CollectionPage, Collections, People } from "./pages/Collections";
import { Home } from "./pages/Home";
import { MovieDetail } from "./pages/MovieDetail";
import { Movies, type MoviesSearch } from "./pages/Movies";
import { Person } from "./pages/Person";
import { Plaza } from "./pages/Plaza";
import { Radio } from "./pages/Radio";
import { Settings } from "./pages/Settings";
import { Tools } from "./pages/Tools";
import { AppShell } from "./shell/AppShell";

const root = createRootRoute({ component: AppShell });

const moviesSearch = (s: Record<string, unknown>): MoviesSearch => ({
  lib: typeof s.lib === "number" ? s.lib : undefined,
  smart: typeof s.smart === "number" ? s.smart : undefined,
  f: (s.f as MoviesSearch["f"]) ?? undefined,
  sort: (s.sort as MoviesSearch["sort"]) ?? undefined,
  page: typeof s.page === "number" && s.page > 1 ? Math.floor(s.page) : undefined,
  q: typeof s.q === "string" && s.q.trim() ? s.q : undefined,
});

const routes = [
  createRoute({ getParentRoute: () => root, path: "/", component: Home }),
  createRoute({ getParentRoute: () => root, path: "/plaza", component: Plaza }),
  createRoute({
    getParentRoute: () => root,
    path: "/movies",
    component: Movies,
    validateSearch: moviesSearch,
  }),
  createRoute({
    getParentRoute: () => root,
    path: "/favorites",
    component: Movies,
    validateSearch: moviesSearch,
  }),
  createRoute({
    getParentRoute: () => root,
    path: "/recent",
    component: Movies,
    validateSearch: moviesSearch,
  }),
  createRoute({ getParentRoute: () => root, path: "/radio", component: Radio }),
  createRoute({ getParentRoute: () => root, path: "/movie/$id", component: MovieDetail }),
  createRoute({ getParentRoute: () => root, path: "/person/$id", component: Person }),
  createRoute({ getParentRoute: () => root, path: "/collections", component: Collections }),
  createRoute({ getParentRoute: () => root, path: "/collection/$id", component: CollectionPage }),
  createRoute({ getParentRoute: () => root, path: "/people", component: People }),
  createRoute({ getParentRoute: () => root, path: "/settings", component: Settings }),
  createRoute({ getParentRoute: () => root, path: "/tools", component: Tools }),
];

export const router = createRouter({
  routeTree: root.addChildren(routes),
  defaultPreload: "intent",
  // 返回列表页时恢复滚动位置
  scrollRestoration: true,
  getScrollRestorationKey: (loc) => loc.href,
});

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}
