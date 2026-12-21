import { defineRouteMiddleware } from "@astrojs/starlight/route-data";
import { BASE, SITE, guidePages } from "./pages.ts";

/**
 * Starlight's own strings on a page in another language. Starlight has these
 * translations, but turning them on through its `locales` setting would also
 * publish an untranslated copy of every English page under that language.
 */
const strings: Record<string, Record<string, string>> = {
  ru: {
    "skipLink.label": "Перейти к содержимому",
    "search.label": "Поиск",
    "search.cancelLabel": "Отменить",
    "menuButton.accessibleLabel": "Меню",
    "tableOfContents.onThisPage": "На этой странице",
    "tableOfContents.overview": "Обзор",
  },
};

/** Sets a guide's language, and links it with its translation for search engines. */
export const onRequest = defineRouteMiddleware(({ locals, url }) => {
  const guide = Object.values(guidePages).find(
    ({ slug }) => url.pathname === `${BASE}${slug}/`,
  );
  if (!guide) return;
  const route = locals.starlightRoute;

  if (guide.translation) {
    const versions = [guide, guidePages[guide.translation]!].sort((a, b) =>
      (a.lang ?? "en").localeCompare(b.lang ?? "en"),
    );
    for (const { slug, lang } of versions) {
      const href = `${SITE}${BASE}${slug}/`;
      const hreflangs = lang ? [lang] : ["en", "x-default"];
      for (const hreflang of hreflangs) {
        route.head.push({
          tag: "link",
          attrs: { rel: "alternate", hreflang, href },
          content: "",
        });
      }
    }
  }

  const { lang } = guide;
  if (!lang) return;
  route.lang = lang;
  route.entryMeta.lang = lang;
  for (const { attrs } of route.head) {
    if (attrs?.property === "og:locale") attrs.content = lang;
  }

  const translated = strings[lang] ?? {};
  const english = locals.t;
  locals.t = Object.assign(
    ((key: string, options?: object) =>
      translated[key] ??
      english(key as never, options as never)) as unknown as typeof english,
    { all: english.all, exists: english.exists, dir: english.dir },
  );
  const overview = route.toc?.items[0];
  if (overview) overview.text = locals.t("tableOfContents.overview");
});
