#!/bin/sh
# Test double: behaves like realesrgan-ncnn-vulkan on a machine without Vulkan.
echo "vkCreateInstance failed -9" >&2
echo "invalid gpu device" >&2
exit 255
