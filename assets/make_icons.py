#!/usr/bin/env python3
"""The Ruztpi Clock icon, in the style and palette of oldraspi-desktop/assets/icons/make.py.

    python3 make_icons.py   # writes the .svg, the 16/32/48 PNGs and the 16/32 .argb files

Needs cairosvg and Pillow.
"""
import io
import math
import os

INK, R, RL, G, GL, C, W = '#3a1020', '#b8143c', '#ec5a80', '#3f8f3a', '#8ccb52', '#fff3dc', '#ffffff'


def circle(x, y, q, f):
    return f'<circle cx="{x}" cy="{y}" r="{q}" fill="{f}"/>'


def line(x1, y1, x2, y2, f, w):
    return f'<path d="M{x1} {y1}L{x2} {y2}" stroke="{f}" stroke-width="{w}" stroke-linecap="round"/>'


body = (
    # two bells and the feet of an alarm clock
    circle(7, 7.5, 5.2, INK) + circle(7, 7.5, 3.4, R) + circle(25, 7.5, 5.2, INK) + circle(25, 7.5, 3.4, R)
    + line(8, 27, 5.5, 30, INK, 3) + line(24, 27, 26.5, 30, INK, 3)
    + circle(16, 17.5, 13.5, INK) + circle(16, 17.5, 11.8, R) + circle(16, 17.5, 9.2, C)
    + ''.join(circle(16 + 7.4 * math.sin(i * math.pi / 2), 17.5 - 7.4 * math.cos(i * math.pi / 2), 0.9, INK)
              for i in range(4))
    + line(16, 17.5, 16, 11.5, INK, 2.2) + line(16, 17.5, 20.5, 19.5, INK, 2.2) + circle(16, 17.5, 1.6, R)
    # the Ruztpi leaf
    + f'<path d="M16 5C17 1 20 0 25 1C24 4.5 20 6 16 5Z" fill="{G}" stroke="{INK}" stroke-width="1.4"/>'
    + f'<path d="M17.5 4.2C19 2.4 21 1.8 23 1.8C21 2.6 19 3 17.5 4.2Z" fill="{GL}"/>'
)


def render():
    import cairosvg
    from PIL import Image
    here = os.path.dirname(os.path.abspath(__file__))
    svg = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32" width="32" height="32">{body}</svg>\n'
    open(f"{here}/ruztpi-clock.svg", "w").write(svg)
    for n in (16, 32, 48):
        png = cairosvg.svg2png(bytestring=svg.encode(), output_width=n, output_height=n)
        open(f"{here}/ruztpi-clock-{n}.png", "wb").write(png)
        if n < 48:
            rgba = Image.open(io.BytesIO(png)).convert("RGBA").tobytes()
            argb = bytearray(rgba)
            argb[0::4], argb[2::4] = rgba[2::4], rgba[0::4]
            open(f"{here}/icon-{n}.argb", "wb").write(argb)


if __name__ == "__main__":
    render()
