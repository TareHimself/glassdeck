import { defineCollection } from "astro:content";
import { z } from "astro/zod";
import { docsLoader } from "@astrojs/starlight/loaders";
import { docsSchema } from "@astrojs/starlight/schema";

export const collections = {
  docs: defineCollection({
    loader: docsLoader(),
    schema: docsSchema({
      extend: z.object({
        /** A reference page, titled in code */
        code: z.boolean().default(false),
        /** The scripts that get what the page describes */
        scripts: z.array(z.string()).default([]),
      }),
    }),
  }),
};
