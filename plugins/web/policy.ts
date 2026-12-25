const ORIGIN = /^https:\/\/[a-z\d.-]+(?::\d{1,5})?$/iu;

export const allowing = (images: readonly string[], script: string): string => {
  const origins = images.filter((image) => image === "https:" || ORIGIN.test(image));
  return [
    "default-src 'none'",
    `script-src 'self' 'sha256-${script}'`,
    "style-src 'self' 'unsafe-inline'",
    ["img-src 'self' data: blob:", ...new Set(origins)].join(" "),
    "font-src 'self' data:",
    "media-src 'self' blob:",
    "connect-src 'self'",
    "form-action 'self'",
    "base-uri 'none'",
    "frame-ancestors 'none'",
  ].join("; ");
};
