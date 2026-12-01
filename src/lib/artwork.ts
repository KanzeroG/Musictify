// Artwork is served by the Rust `artwork://` protocol, keyed by content hash.
// WebView2 (Windows) exposes custom schemes as http://<scheme>.localhost.
const isWindows = typeof navigator !== "undefined" && /Windows/i.test(navigator.userAgent);

export function artworkUrl(id: string | null | undefined): string | null {
  if (!id) return null;
  return isWindows ? `http://artwork.localhost/${id}` : `artwork://localhost/${id}`;
}

const colorCache = new Map<string, string>();

/**
 * Average colour of an artwork image, darkened for use behind white text. Computed on a tiny
 * canvas and cached per id, so it's cheap after the first call.
 */
export function dominantColor(id: string): Promise<string | null> {
  const cached = colorCache.get(id);
  if (cached) return Promise.resolve(cached);
  const url = artworkUrl(id);
  if (!url) return Promise.resolve(null);
  return new Promise((resolve) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.decoding = "async";
    img.onload = () => {
      try {
        const size = 16;
        const canvas = document.createElement("canvas");
        canvas.width = size;
        canvas.height = size;
        const ctx = canvas.getContext("2d", { willReadFrequently: true });
        if (!ctx) return resolve(null);
        ctx.drawImage(img, 0, 0, size, size);
        const { data } = ctx.getImageData(0, 0, size, size);
        let r = 0;
        let g = 0;
        let b = 0;
        let weight = 0;
        for (let i = 0; i < data.length; i += 4) {
          // Weight saturated pixels higher so covers don't all average to grey.
          const max = Math.max(data[i], data[i + 1], data[i + 2]);
          const min = Math.min(data[i], data[i + 1], data[i + 2]);
          const w = 1 + (max - min) / 32;
          r += data[i] * w;
          g += data[i + 1] * w;
          b += data[i + 2] * w;
          weight += w;
        }
        const scale = (v: number) => Math.round((v / weight) * 0.55);
        const color = `rgb(${scale(r)}, ${scale(g)}, ${scale(b)})`;
        colorCache.set(id, color);
        resolve(color);
      } catch {
        resolve(null);
      }
    };
    img.onerror = () => resolve(null);
    img.src = url;
  });
}
