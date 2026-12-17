"""Original indexed terrain and sky artwork for Salt Meadow and Cloudwell."""
import math


def ramp(start, end, count):
    return [tuple(round(a + (b - a) * i / (count - 1)) for a, b in zip(start, end))
            for i in range(count)]


def palette(sprite_colors, meadow):
    sky = ((36, 88, 142), (249, 213, 158)) if meadow else ((48, 65, 121), (211, 200, 225))
    earth = [
        ((42, 63, 47), (170, 183, 96)), ((57, 67, 47), (217, 188, 113)),
        ((46, 72, 61), (145, 193, 137)), ((38, 74, 100), (125, 198, 196)),
        ((62, 54, 68), (179, 157, 153)), ((93, 71, 47), (231, 204, 144)),
    ]
    colors = sprite_colors + ramp(*sky, 64)
    colors += ramp((139, 160, 181), (255, 243, 211), 16)
    colors += ramp((82, 97, 128), (190, 185, 173), 16)
    for dark, light in earth:
        colors += ramp(dark, light, 16)
    colors += ramp((136, 93, 92), (255, 236, 182), 16)
    colors += ramp((31, 45, 62), (249, 249, 224), 32)
    return colors


def terrain_atlas():
    pixels = bytearray()
    for y in range(608):
        for x in range(256):
            tile = x // 32 + 8 * (y // 32)
            u, v = x % 32, y % 32
            material = tile % 6
            band = (u // 5 + v // 4 + tile * 3) % 7
            if material == 3:
                # Broken horizontal highlights on running water.
                value = 5 + ((v + (u // 7)) % 8) // 2
                if ((u + 2 * v) % 17 < 7 and v % 7 == 1):
                    value += 5
            else:
                # Three-pixel grass clumps and exposed stone hues form each repeating tile.
                value = 5 + band // 2 + ((u * 3 + v * 7 + u * v) % 13 < 3)
                if (u + v // 2 + tile) % 11 == 3 and v % 6 in (1, 2, 3):
                    value += 3
                if material in (1, 4) and (u + v * 2) % 19 < 3:
                    value = 3
            pixels.append(112 + 16 * material + value)
    return pixels


def sky(meadow):
    pixels = bytearray()
    for y in range(256):
        for x in range(256):
            wave = math.tau * x / 256
            row = (y + 128) % 256
            light = min(63, 8 + row * 55 // 160)
            color = 16 + light
            # Fleecy bands thin towards their edges. The panorama wraps at either edge.
            wave_height = 5 * math.sin(3 * wave) + 2 * math.sin(7 * wave)
            stripe = (row - (75 if meadow else 82) - wave_height) % 51
            if 10 < stripe < 15 + 5 * math.sin(2 * wave) and math.cos(4 * wave) > -0.35:
                color = 80 + min(15, 7 + int(stripe - 10))
            ridge = 150 + 6 * math.sin(3 * wave) + 4 * math.cos(7 * wave)
            if row > ridge:
                color = 96 + min(15, int((row - ridge) / 3))
            pixels.append(color)
    return pixels
