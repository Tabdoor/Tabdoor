// Whether this build is a hosted service's site, set at build time by
// blog/plugin.ts: true when the operator is named (TABDOOR_OPERATOR_NAME,
// _EMAIL and _COUNTRY). A hosted build has the landing page with prices, the
// blog and the legal pages. Without it, the plain open-source build, `/`
// goes straight to logging in, and nothing mentions plans or prices.
declare global {
  /** Replaced by a literal at build time (blog/plugin.ts); use it directly where code should drop out of the open-source build. */
  const __TABDOOR_HOSTED__: boolean;
  /** TABDOOR_SITE_URL, the site's public address, or ''. */
  const __TABDOOR_SITE_URL__: string;
}

export const HOSTED: boolean = __TABDOOR_HOSTED__;
