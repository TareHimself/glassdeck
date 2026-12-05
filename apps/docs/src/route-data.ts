import { defineRouteMiddleware } from "@astrojs/starlight/route-data";

/** `system.gpu()` reads as `gpu` in the contents of the `system` page. */
function short(heading: string, page: string): string {
  const call = heading.replace(/\(\)$/, "");
  for (const separator of [".", ":"]) {
    if (call.startsWith(page + separator)) return call.slice(page.length + 1);
  }
  return call;
}

/** The part of the site a page is in, such as `guides`, from `/glassdeck/main/guides/options/`. The docs open on the first guide. */
function part(href: string): string {
  const base = import.meta.env.BASE_URL.replace(/\/$/, "");
  return href.slice(base.length).split("/").filter(Boolean)[1] ?? "guides";
}

export const onRequest = defineRouteMiddleware((context) => {
  const route = context.locals.starlightRoute;
  if (route.toc) {
    route.toc.items = route.toc.items.filter((item) => item.slug !== "_top");
    if (route.entry.data.code) {
      for (const item of route.toc.items) item.text = short(item.text, route.entry.data.title);
    }
    if (route.toc.items.length === 0) route.toc = undefined;
  }
  // Previous and Next stay within the guides, or within the reference.
  const here = part(context.url.pathname);
  const { prev, next } = route.pagination;
  if (prev && part(prev.href) !== here) route.pagination.prev = undefined;
  if (next && part(next.href) !== here) route.pagination.next = undefined;
});
