# ComfyUI for paper-doll raven art: agent tooling and pipeline

Researched 2026-12-03. Star counts and last-push dates come from the GitHub API on that date. Nothing was installed or run. Claims marked (unverified) come from my background knowledge or from search summaries, not from a page I read.

## 1. Agent tooling for driving ComfyUI

| Tool | Org | Stars | Last push | What it does |
|---|---|---|---|---|
| comfy-cli https://github.com/Comfy-Org/comfy-cli | Comfy Org (official) | 1073 | 2026-12-03 | Installs and launches ComfyUI, manages custom nodes (install, update, snapshot, bisect), downloads models from CivitAI/HF/URL, runs workflows locally or on Comfy Cloud, and converts UI JSON to API JSON. GPL-3.0. |
| comfy-mcp https://github.com/Comfy-Org/comfy-mcp (PyPI `comfy-mcp`) | Comfy Org (official) | 387 | 2026-12-03 | Local stdio MCP server wrapping comfy-cli. It has about 42 tools: run_workflow, generate_image, job/fetch_outputs, validate and edit workflows, search nodes/models/templates, download_model, install_node, launch/stop ComfyUI, free_memory. Default target is 127.0.0.1:8188. Needs Python 3.10+ and comfy-cli >=1.14.0. The README says it is beta. License is AGPL-3.0-or-later OR Commercial. |
| comfy-skills https://github.com/Comfy-Org/comfy-skills | Comfy Org (official) | 279 | 2026-12-02 | Claude Code marketplace with three plugins. `comfy-local` wires up comfy-mcp for your own ComfyUI. It needs `uv` and pins comfy-mcp 0.11.x. `comfy-cloud` is the hosted MCP and skills (includes remove-background and consistent-characters). `comfy-sdk` is app-building guidance. |
| comfyui-mcp https://github.com/artokun/comfyui-mcp | artokun (individual) | 977 | 2026-11-30 | Community MCP server and Claude Code plugin, MIT. About 38 tools by the README (a search snippet said 108 tools and 29 skills, so the counts conflict). It is local-first. It has download_model (to the right folder), list_local_models, search_custom_nodes, enqueue_workflow, clear_vram, and more. |

Install for Claude Code (from the comfy-skills README, read 2026-12-03):
```
/plugin marketplace add Comfy-Org/comfy-skills
/plugin install comfy-local@comfy-skills
```
Prerequisites: `uv`, and `comfy --version` of at least 1.14.0 on the PATH the server starts with.

Trust signals: all three Comfy Org repos are pushed to daily, the org owns the ComfyUI repo (149k stars), and the skills repo has 64 commits. The weak point is that comfy-mcp and comfy-skills are young and pre-1.0. The plugin pins `comfy-mcp>=0.11,<0.12` because tool names can change between minors. artokun is the more starred community option, but it is a single maintainer.

Recommendation: use official comfy-local (comfy-mcp). Fall back to plain comfy-cli and the ComfyUI HTTP API (`POST /prompt`) if the MCP proves flaky. Cloud skills and partner models spend credits and are not needed.

Unsure about: whether comfy-mcp works smoothly against an existing `~/ComfyUI` that was not made by `comfy install` (it may expect a comfy-cli workspace; set it with `comfy set-default`). I did not check how it handles ROCm.

## 2. Best practice for consistent, transparent character parts

### Base model
- **SDXL** (already installed): the fastest option, with a mature ecosystem (LoRAs, ControlNet, IP-Adapter, LayerDiffuse). It handles flat, hard-edged silhouettes fine. Weak at following anatomy instructions or "separate parts" prompts. Comfortable on 24 GB.
- **Flux.1 dev / Kontext dev** (https://huggingface.co/black-forest-labs/FLUX.1-Kontext-dev): better prompt adherence, and Kontext edits an input image while keeping the character. Fits 24 GB in fp8 or GGUF. The licence is non-commercial ("other"), so check it before shipping the art. Pixel-art LoRA choice is thinner than for SDXL (unverified).
- **Qwen-Image / Qwen-Image-Edit-2509** (Apache-2.0; https://huggingface.co/Qwen/Qwen-Image-Edit-2509): strong prompt following and multi-image edit. It is large, so use fp8 or GGUF on 24 GB. Pixel-art LoRAs exist for it (search results listed one by artificialguybr, not verified).
- **Qwen-Image-Layered** (Apache-2.0, released 2025-12; https://huggingface.co/Qwen/Qwen-Image-Layered; ComfyUI doc https://docs.comfy.org/tutorials/image/qwen/qwen-image-layered): splits one image into RGBA layers. Files are listed on that doc page (bf16 or fp8mixed, plus its own VAE). It is slow. The prompt describes the whole image, so you cannot say "this layer is the left wing". Layer order is only the batch index. The doc says to check that the layers composite back to the original. It is trained on general images, so layers will be semantic blobs, not clean puppet joints. Treat it as an experiment, not the main route.
- ROCm: I found no known CUDA-only blocker for the models and nodes below. LayerDiffuse relies on diffusers and the installed torch. BiRefNet/RMBG are plain PyTorch. Avoid anything needing xformers, bitsandbytes or Nunchaku, which are CUDA-centric (unverified for ROCm; the ComfyUI default attention path is fine).

### Transparent output
- **LayerDiffuse, SDXL**: https://github.com/huchenlei/ComfyUI-layerdiffuse (1771 stars, last push 2025-02-25, so stale but SDXL-stable). It is SDXL/SD1.5 only. The README warns that RGBA decoding needs dimensions that are multiples of 64, and that its diffusers requirement can clash with other nodes (use a separate venv if so). It gives real alpha with soft semi-transparent edges, which is useful for fur/feathers but not for hard pixel edges. The README does not say where to get the weights; follow the repo's workflow examples.
- **Flux LayerDiffuse**: community forks (e.g. ComfyUI_FluxLayerDiffuse by leeguandong, DenRakEiw nodes). I did not check their quality or maintenance, so treat them as hobby grade.
- **Background removal**: BiRefNet (https://github.com/ZhengPeng7/BiRefNet, 4478 stars, pushed 2026-11-30) via ComfyUI nodes https://github.com/1038lab/ComfyUI-RMBG (2265 stars, pushed 2026-11-24, bundles BiRefNet, RMBG-2.0, SAM and others) or https://github.com/lldacing/ComfyUI_BiRefNet_ll (297, last push 2025-06). Easiest for this style: generate on a flat contrasting background (pure magenta or mid-grey), then key it out. For flat-colour sprites with hard edges this is cleaner than LayerDiffuse. Also check that the RMBG-2.0 model licence (CC BY-NC, I believe, unverified) suits you; BiRefNet itself is MIT (unverified).

### Consistency between parts
- Generating each part separately gives mismatched style, scale and lighting. Best practice is **one full-character sheet, then cut the parts from it**, or **one canonical raven, then derive parts with an edit model** (Kontext / Qwen-Image-Edit: "remove the head and wings, leave only the body", "show only the left wing, same style, flat background").
- Pose the bird in a neutral, spread-out "T-pose" or exploded layout so the parts do not overlap. The part boundaries then lie in empty space you can cut cleanly. Overlap is exactly what you need to hide joints later, so ask for extra body or wing overlap in the source.
- **Reference conditioning**: IP-Adapter plus (https://github.com/cubiq/ComfyUI_IPAdapter_plus, 6201 stars, last push 2025-04-14; the author put it in maintenance only mode, so SDXL works but it is not getting new features). Good for style carry-over on SDXL. For Flux/Qwen the edit models do this job.
- **ControlNet** for line or pose: https://github.com/Fannovel16/comfyui_controlnet_aux (4307 stars, pushed 2026-11-17) for preprocessors, and https://github.com/Kosinkadink/ComfyUI-Advanced-ControlNet (1024, pushed 2026-07-28). Use a hand-drawn part silhouette or line layout as the control image so every raven has the same proportions.
- Fixed seed plus a small LoRA trained on your chosen raven (via ai-toolkit/kohya, outside ComfyUI) is the strongest consistency tool, but it costs a training run. Unverified claim: 15-30 images of a sheet are enough for a simple flat-style character.

### Pixel-art pipeline
- SDXL LoRA: Pixel Art XL by nerijs (https://huggingface.co/nerijs/pixel-art-xl, 671 likes, base SDXL 1.0, licence listed as creativeml-openrail-m). Generate at 1024 with a style-matching prompt, which is not at final size.
- Downscale: generated "pixel art" is not grid-aligned, so use a nearest-neighbour or box downscale to the target size (about 48 px for the raven, 40 px tall branch) rather than trusting the model's pixels. Do this in code (Pillow, `Image.NEAREST` or `BOX`), not in ComfyUI, so it is repeatable.
- Palette: quantise to a fixed 8-16 colour theme palette (Pillow `quantize` with a custom palette, no dithering). Reserve distinct palette indices for the eye and wing-accent colours so the runtime recolour masks can be derived from them exactly.
- ComfyUI helper: https://github.com/dimtoneff/ComfyUI-PixelArt-Detector (457 stars, last push 2025-10-31). Grid detection and palette tools. Optional; Pillow scripts are enough.
- Alternative that skips pixel LoRAs: generate crisp vector-like flat shapes, downscale with area averaging, then threshold alpha to 0/255 to keep edges hard.

### Other well-known nodes
- ComfyUI-Manager (https://github.com/Comfy-Org/ComfyUI-Manager, 17009 stars, pushed 2026-12-03) for installs.
- ComfyUI-KJNodes (https://github.com/kijai/ComfyUI-KJNodes, 3519, pushed 2026-12-01): image/mask utilities, resize, crop.
- SAM2 segmentation: https://github.com/kijai/ComfyUI-segment-anything-2 (1221, last push 2025-09-28), for pulling parts from a sheet by clicking points. For a sheet with spaced parts, plain connected-component labelling in Python is more reliable.

## 3. Recommended pipeline (8 steps)

1. **Tooling**: install `uv` and comfy-cli (>=1.14.0), then `/plugin install comfy-local@comfy-skills`. Update ComfyUI (the clone is from 2026-11-15) and install ComfyUI-Manager.
2. **Models**: keep `sd_xl_base_1.0.safetensors`. Add the Pixel Art XL LoRA. Install ComfyUI-RMBG (BiRefNet model), ComfyUI-layerdiffuse (try it, may be unneeded), controlnet_aux and Advanced-ControlNet, plus an SDXL lineart/canny ControlNet. Evaluate one edit model next: Qwen-Image-Edit-2509 (fp8) if you want permissive licensing, or Flux Kontext dev if the licence is acceptable.
3. **Hero raven**: generate one canonical raven (side view, spread, flat colour background) on SDXL plus the pixel-art LoRA, using a ControlNet with your own silhouette. Pick one image and keep it as the master.
4. **Parts**: either (a) ask the edit model for an exploded sheet (body, head, wings, tail, legs spaced apart on a flat background, extra overlap at the joints), or (b) paint over / split the master by hand. Try Qwen-Image-Layered on the master as a side experiment only.
5. **Cut-out**: key out the background with BiRefNet (RMBG node), then split the sheet into parts by connected components. Save each part as a full-size PNG with the same canvas and with its pivot coordinates recorded.
6. **Reduce**: in a Python script, downscale each part with nearest neighbour or box filter at one common scale factor (the same factor for every part so proportions hold), threshold alpha to hard edges, quantise to the shared neon palette, and write out the eye and accent masks by palette index.
7. **Branch**: generate the horizontal branch with the same style, wrapped for tiling (use a tiling or circular-padding node, or generate 2-3x width and cut two matching crops). Fix the seam by hand or with an edge-blend inpaint, then verify by tiling it 3x in a test view.
8. **Drive from code**: call the workflows through comfy-mcp (`run_workflow` with an API-format JSON) so every step is scripted and the seeds are recorded. Review each part layered in the actual animation before approving.

## Risks (what usually goes wrong with cut-out parts)
- **Joint seams and gaps**: parts have no overlap, so rotation reveals a hole. Fix: ask for overlap, extend each part under its neighbour, and put draw order and pivot where the overlap is thickest.
- **Misalignment**: parts from separate generations do not share scale, outline weight or lighting. Cut from one sheet and use one global scale factor.
- **Occluded areas**: where the wing covers the body, the body underneath does not exist. Edit models can hallucinate it, but the result may not match. Check for missing pixels in the body behind each wing.
- **Haloing**: leftover background colour on edges after keying. Use a background colour absent from the palette and erode the alpha by 1 px before downscaling.
- **Soft or noisy edges**: diffusion output is not hard-edged, and LayerDiffuse alpha is soft. Threshold alpha and quantise after downscaling.
- **Palette drift**: separately quantised parts end up with different colours. Quantise all parts to one fixed palette.
- **Mask bleed**: recolour masks derived from fuzzy colour regions flicker at 48 px. Derive them from exact palette indices, not from thresholds.
- **Tiny size**: at 40-56 px, details from a 1024 image are lost. Prompt for bold, large shapes, and consider hand-touching the final sprites.
- **Tool churn**: comfy-mcp and its plugin are pre-1.0, so pin versions. LayerDiffuse and IP-Adapter plus have not been pushed since early 2025 and may break against new ComfyUI. Also, this ComfyUI clone is from 2026-11-15, so ensure it is updated before using Qwen models.
- **Licences**: Flux Kontext dev is non-commercial; check RMBG-2.0 and any LoRA licence if the art will ship.
