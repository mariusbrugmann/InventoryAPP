// Shrinks a picture until a receipt printer can use it.
const MAX_WIDTH = 576; // dots across 80 mm paper
const MAX_HEIGHT = 288;

export async function logoFromFile(file: File): Promise<string> {
  if (!file.type.startsWith("image/")) throw new Error("That file is not a picture. Choose a PNG, JPG or SVG.");
  const url = URL.createObjectURL(file);
  try {
    const img = new Image();
    img.src = url;
    await img.decode().catch(() => {
      throw new Error("That picture could not be opened. Try saving it as PNG first.");
    });
    // An SVG without a size reports 0.
    const w = img.naturalWidth || MAX_WIDTH;
    const h = img.naturalHeight || MAX_HEIGHT;
    const scale = Math.min(1, MAX_WIDTH / w, MAX_HEIGHT / h);
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(w * scale));
    canvas.height = Math.max(1, Math.round(h * scale));
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error("That picture could not be opened. Try saving it as PNG first.");
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
    return canvas.toDataURL("image/png");
  } finally {
    URL.revokeObjectURL(url);
  }
}
