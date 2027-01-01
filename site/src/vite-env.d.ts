/// <reference types="astro/client" />

declare const __SITE_BUILD__: boolean;

declare module 'virtual:root-redirect' {
  const script: string;
  export default script;
}

// Plain tsc cannot load Astro templates. astro check validates the templates themselves.
declare module '*.astro' {
  const component: import('astro/runtime/server/index.js').AstroComponentFactory;
  export default component;
}
