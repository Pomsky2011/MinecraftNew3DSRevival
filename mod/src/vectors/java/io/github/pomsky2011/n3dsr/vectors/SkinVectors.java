package io.github.pomsky2011.n3dsr.vectors;

import com.mojang.blaze3d.platform.NativeImage;
import java.io.PrintWriter;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Random;
import net.minecraft.client.renderer.texture.SkinTextureDownloader;

/**
 * Parity vectors for n3dsr-assets' skin processing (DESIGN.md §13, 2026-10-25): what the game's
 * skin downloader makes of 64×32 and 64×64 skins of noise, a few of them with the hat area fully
 * solid (the case its old-skin transparency hack clears). Each is {@code <height> <variant>} then
 * the input's and the output's texels as RGBA hex, rows top first.
 */
public final class SkinVectors {
	public static void main(String[] args) throws Exception {
		Method process = SkinTextureDownloader.class.getDeclaredMethod("processLegacySkin", NativeImage.class, String.class);
		process.setAccessible(true);
		try (PrintWriter out = new PrintWriter(Files.newBufferedWriter(Path.of(args[0])))) {
			Random random = new Random(0x5E1AL);
			int number = 0;
			for (int height : new int[] {32, 64}) {
				for (int variant = 0; variant < 6; variant++) {
					NativeImage image = new NativeImage(64, height, true);
					// Variants 0-1: all alpha; 2-3: solid hat area; 4-5: mostly clear.
					for (int y = 0; y < height; y++) {
						for (int x = 0; x < 64; x++) {
							int alpha = switch (variant / 2) {
								case 0 -> random.nextInt(256);
								case 1 -> (x >= 32 && y < 32) ? 128 + random.nextInt(128) : random.nextInt(256);
								default -> random.nextInt(8) == 0 ? 255 : 0;
							};
							image.setPixel(x, y, alpha << 24 | random.nextInt(1 << 24));
						}
					}
					out.println("skin " + height + " " + number++);
					out.println(hex(image));
					NativeImage made = (NativeImage) process.invoke(null, image, "vector");
					out.println(hex(made));
				}
			}
		}
	}

	/** The texels as {@code rrggbbaa} words, space-separated. */
	static String hex(NativeImage image) {
		StringBuilder text = new StringBuilder();
		for (int y = 0; y < image.getHeight(); y++) {
			for (int x = 0; x < image.getWidth(); x++) {
				int argb = image.getPixel(x, y);
				text.append(String.format("%02x%02x%02x%02x ", argb >> 16 & 0xFF, argb >> 8 & 0xFF, argb & 0xFF, argb >>> 24));
			}
		}
		return text.toString().trim();
	}
}
