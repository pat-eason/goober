// The drawings of a picture, and the picture when it does not move.

import { useEffect, useRef, useState } from "react";
import type { Picture } from "./day.ts";
import { draw, HEIGHT, WIDTH } from "./layers.ts";

/** The drawings, once they are there. Undefined for a moment before. */
export function useSheet(picture: Picture): HTMLImageElement | undefined {
  const [sheet, setSheet] = useState<{
    of: Picture;
    image: HTMLImageElement;
  }>();
  useEffect(() => {
    let wanted = true;
    const image = new Image();
    image.src = `banners/${picture}.png`;
    image.decode().then(
      () => {
        if (wanted) setSheet({ of: picture, image });
      },
      // Then there is no picture, and everything else works.
      () => {},
    );
    return () => {
      wanted = false;
    };
  }, [picture]);
  return sheet?.of === picture ? sheet.image : undefined;
}

/**
 * What to draw with. Nothing reads the pixels, but this is what keeps them out
 * of the graphics processor, and for so few of them the whole costs less then.
 */
export const contextOf = (canvas: HTMLCanvasElement | null) =>
  canvas?.getContext("2d", { alpha: false, willReadFrequently: true });

/** A picture as it is when it opens. */
export function Still({ picture }: { picture: Picture }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const sheet = useSheet(picture);
  useEffect(() => {
    const context = contextOf(canvas.current);
    if (sheet && context) draw(context, sheet, picture, 0);
  }, [sheet, picture]);
  return (
    <canvas
      ref={canvas}
      width={WIDTH}
      height={HEIGHT}
      data-picture={picture}
      data-drawn={sheet !== undefined}
    />
  );
}
