export function wrapCanvasText(text: string, maxWidth: number, measureWidth: (text: string) => number): string[] {
  const lines: string[] = [];
  for (const paragraph of text.split(/\r\n?|\n/)) {
    let line = '';
    for (const word of paragraph.match(/\S+/g) ?? []) {
      const joined = line ? `${line} ${word}` : word;
      if (measureWidth(joined) <= maxWidth) {
        line = joined;
        continue;
      }
      if (line) lines.push(line);
      line = '';
      if (measureWidth(word) <= maxWidth) {
        line = word;
        continue;
      }
      for (const character of word) {
        if (line && measureWidth(line + character) > maxWidth) {
          lines.push(line);
          line = '';
        }
        line += character;
      }
    }
    lines.push(line);
  }
  return lines;
}

export function gameErrorHeading(message: string, campaign: boolean): string {
  if (!campaign) return 'Game connection failed';
  if (/WebGL|graphics context/i.test(message)) return 'Graphics unavailable';
  if (/Unable to load \/play\/|Failed to fetch|NetworkError/i.test(message)) return 'Download interrupted';
  return 'Browser game stopped';
}

export function drawConnectionError(ctx: CanvasRenderingContext2D, message: string, campaign = false): void {
  const { width, height } = ctx.canvas;
  const margin = 30;
  const textWidth = width - 2 * margin;
  const lineHeight = 24;
  const chromeHeight = 3 * lineHeight;
  ctx.save();
  ctx.fillStyle = '#100d0b';
  ctx.fillRect(0, 0, width, height);
  ctx.fillStyle = '#f4d79f';
  ctx.font = '18px sans-serif';
  ctx.textBaseline = 'top';
  const lines = wrapCanvasText(message, textWidth, text => ctx.measureText(text).width);
  const messageHeight = Math.min(lines.length * lineHeight, height - 2 * margin - chromeHeight);
  const top = (height - messageHeight - chromeHeight) / 2;
  ctx.fillText(gameErrorHeading(message, campaign), margin, top, textWidth);
  ctx.fillText('Click or press a key to retry', margin, top + messageHeight + 2 * lineHeight, textWidth);
  ctx.translate(margin, top + 1.5 * lineHeight);
  ctx.scale(1, messageHeight / (lines.length * lineHeight));
  lines.forEach((line, index) => ctx.fillText(line, 0, index * lineHeight, textWidth));
  ctx.restore();
}
