## Which file to take

**The program `om-struct`** answers questions about Odoo models in the terminal and checks modules. This command takes the
right file for your processor (`om-struct-linux-x86_64` or `om-struct-linux-aarch64`):

```bash
curl -fL --create-dirs -o ~/.local/bin/om-struct "https://github.com/TesaLazarenko/om_struct/releases/download/vVERSION/om-struct-linux-$(uname -m)" && chmod +x ~/.local/bin/om-struct
```

**The Python package `om_struct`** (`.whl`, Linux, Python 3.10+) is for your own scripts and tools:

```bash
pip install "https://github.com/TesaLazarenko/om_struct/releases/download/vVERSION/om_struct-VERSION-cp310-abi3-manylinux_2_17_$(uname -m).whl"
```

| File | What it is |
|---|---|
| `om-struct-linux-…` | the program, one file for any Linux |
| `om-struct-SHA256SUMS` | checksums of the program |
| `om_struct-….whl` | the ready Python package |
| `om_struct-….tar.gz` | the sources of the Python package, to build it elsewhere |

Guides: [the program](https://github.com/TesaLazarenko/om_struct/blob/vVERSION/cli/README.en.md) ([українською](https://github.com/TesaLazarenko/om_struct/blob/vVERSION/cli/README.md)),
[Python](https://github.com/TesaLazarenko/om_struct/blob/vVERSION/python/README.en.md) ([українською](https://github.com/TesaLazarenko/om_struct/blob/vVERSION/python/README.md)),
[what the project is](https://github.com/TesaLazarenko/om_struct/blob/vVERSION/README.en.md) ([українською](https://github.com/TesaLazarenko/om_struct/blob/vVERSION/README.md)).
