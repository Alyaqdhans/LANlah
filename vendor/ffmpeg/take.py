"""Takes over from FFmpeg what LANlah needs of it: take.py SOURCE VULKAN BUILT...

SOURCE is the source of FFmpeg, VULKAN the folder `include` of the headers of Vulkan, and every
BUILT is a folder that `configure.sh` has made, named like the target of Rust. What comes out is the
folder `src` with every file that any of them needs, `vulkan` with the headers, and for each of them
a folder in `config` with its settings and the list of what has to be compiled. Nothing in `src` and
`vulkan` is changed.
"""
import re
import shutil
import sys
from pathlib import Path

LIBRARIES = ["libavutil", "libavcodec", "libavformat", "libswresample", "libswscale"]
# What `make` adds for static libraries, if the processor has it.
KINDS = {
    "": None,
    "X86ASM-": "HAVE_X86ASM",
    "ARMV8-": "HAVE_ARMV8",
    "NEON-": "HAVE_NEON",
    "SVE-": "HAVE_SVE",
    "SVE2-": "HAVE_SVE2",
    "SME-": "HAVE_SME",
    "SME2-": "HAVE_SME2",
}
GENERATED = {
    "config.h", "config_components.h", "config.asm", "config_components.asm",
    "libavutil/avconfig.h",
    "libavcodec/codec_list.c", "libavcodec/parser_list.c", "libavcodec/bsf_list.c",
    "libavformat/demuxer_list.c", "libavformat/muxer_list.c", "libavformat/protocol_list.c",
}


class Make:
    """Understands as much of a Makefile as the lists of FFmpeg need."""

    def __init__(self, source, settings):
        self.source = source
        self.names = dict(settings)

    def expand(self, text):
        while True:
            found = re.search(r"\$\(([^()$]*)\)", text)
            if not found:
                return text
            inner = found[1]
            if inner.startswith("if "):
                condition, _, rest = inner[3:].partition(",")
                yes, _, no = rest.partition(",")
                value = yes if condition.strip() else no
            elif re.fullmatch(r"[\w!.\-]+", inner):
                value = self.names.get(inner, "")
            else:
                value = ""
            text = text[: found.start()] + value + text[found.end():]

    def read(self, path):
        if not path.exists():
            return
        text = path.read_text(encoding="utf-8").replace("\\\n", " ")
        skipping = []
        for line in text.split("\n"):
            line = line.split("#")[0].rstrip()
            word = line.split(None, 1)
            if not word:
                continue
            if word[0] in ("ifdef", "ifndef", "ifeq", "ifneq"):
                if word[0] == "ifdef":
                    holds = bool(self.names.get(word[1].strip()))
                elif word[0] == "ifndef":
                    holds = not self.names.get(word[1].strip())
                else:
                    left, _, right = word[1].strip().strip("()").partition(",")
                    holds = self.expand(left).strip() == self.expand(right).strip()
                    holds = holds == (word[0] == "ifeq")
                skipping.append(not holds)
                continue
            if word[0] == "else" and skipping:
                skipping[-1] = not skipping[-1]
                continue
            if word[0] == "endif" and skipping:
                skipping.pop()
                continue
            if any(skipping) or line.startswith("\t"):
                continue
            if word[0] in ("include", "-include"):
                inner = self.expand(word[1]).strip()
                self.read(Path(inner) if Path(inner).is_absolute() else self.source / inner)
                continue
            found = re.fullmatch(r"([^=:+?\s]+(?:\([^)]*\))*[^=:+?\s]*)\s*(\+=|:=|\?=|=)\s*(.*)", line)
            if found:
                name, how, value = self.expand(found[1]), found[2], self.expand(found[3])
                before = self.names.get(name, "")
                self.names[name] = f"{before} {value}" if how == "+=" else value

    def objects(self):
        names = []
        for kind, needs in KINDS.items():
            if needs is None or self.names.get(needs) == "yes":
                names += [f"{kind}OBJS", f"{kind}OBJS-yes"]
        names += ["STLIBOBJS", "STLIBOBJS-yes"]
        return [part for name in names for part in self.names.get(name, "").split()]


def settings_of(built):
    settings = {}
    for line in (built / "ffbuild/config.mak").read_text(encoding="utf-8").splitlines():
        name, equals, value = line.partition("=")
        if equals:
            settings[name] = value.strip()
    return settings


def sources_of(source, built):
    """Everything that has to be compiled. Some of it was made by programs of FFmpeg, and stands in
    what was built instead of the source."""
    settings = settings_of(built)
    arch = settings["ARCH"]
    found, made = [], []
    for library in LIBRARIES:
        make = Make(source, settings)
        make.names |= {"SRC_PATH": str(source).replace("\\", "/"), "SUBDIR": f"{library}/"}
        for name in [n for n in make.names if "OBJS" in n]:
            del make.names[name]
        make.read(source / library / "Makefile")
        make.read(source / library / arch / "Makefile")
        make.read(source / library / settings.get("INTRINSICS", "none") / "Makefile")
        for name in dict.fromkeys(make.objects()):
            stem = f"{library}/{name.removesuffix('.o')}"
            endings = (".c", ".asm", ".S", ".m")
            own = [stem + ending for ending in endings if (source / (stem + ending)).exists()]
            new = [stem + ending for ending in endings if (built / (stem + ending)).exists()]
            if not own and not new:
                sys.exit(f"nobody knows what {stem} is made of")
            found += own[:1]
            made += new[:1] if not own else []
    return sorted(dict.fromkeys(found)), sorted(dict.fromkeys(made))


# What stands in for headers that old compilers do not have.
COMPAT = ["compat/atomics", "compat/atomics/win32", "compat/stdbit"]
INCLUDE = re.compile(r'^\s*[#%]\s*include\s+[<"]([^>"]+)[>"]', re.M)


def includes_of(source, path, name):
    """What a file includes that is somewhere else than the source."""
    text = path.read_text(encoding="utf-8", errors="replace")
    places = [f"{Path(name).parent.as_posix()}/{found}" for found in INCLUDE.findall(text)]
    places += INCLUDE.findall(text)
    return [place for place in places if (source / place).is_file()]


def needed_by(source, first, others=()):
    """These files and everything that they include. Whatever is not in the source may be in one of
    the other folders, and is returned with the number of that."""
    all_files, waiting, elsewhere = set(), list(first), set()
    while waiting:
        name = waiting.pop()
        if name in all_files:
            continue
        all_files.add(name)
        text = (source / name).read_text(encoding="utf-8", errors="replace")
        for included in INCLUDE.findall(text):
            for folder in (Path(name).parent.as_posix(), ".", *COMPAT):
                path = re.sub(r"^\./", "", f"{folder}/{included}")
                path = str(Path(path)).replace("\\", "/")
                parts = []
                for part in path.split("/"):
                    parts.pop() if part == ".." and parts else parts.append(part)
                path = "/".join(parts)
                if (source / path).is_file():
                    waiting.append(path)
                    break
            else:
                found = [other for other in others if (other / included).is_file()]
                elsewhere |= {(other, included) for other in found[:1]}
    return all_files, elsewhere


def main():
    here = Path(__file__).resolve().parent
    source, vulkan = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
    targets = [Path(built).resolve() for built in sys.argv[3:]]
    everything, headers = set(), set()
    shutil.rmtree(here / "config", ignore_errors=True)
    for built in targets:
        sources, made = sources_of(source, built)
        needed, elsewhere = needed_by(source, sources, [vulkan])
        for name in made:
            needed |= needed_by(source, includes_of(source, built / name, name))[0]
        everything |= needed
        if settings_of(built).get("CONFIG_VULKAN") == "yes":
            headers |= {name for _, name in elsewhere}
        config = here / "config" / built.name
        for name in sorted(GENERATED | set(made)):
            if (built / name).exists():
                (config / name).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(built / name, config / name)
        # Otherwise, `make` would write this.
        version = (source / "RELEASE").read_text(encoding="utf-8").strip()
        (config / "libavutil/ffversion.h").write_text(f'#define FFMPEG_VERSION "{version}"\n',
                                                      encoding="utf-8", newline="\n")
        lines = [*sources, *(f"made:{name}" for name in made)]
        (config / "sources.txt").write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
        print(f"{built.name}: {len(lines)} files to compile")
    shutil.rmtree(here / "src", ignore_errors=True)
    for name in sorted(everything | {"COPYING.LGPLv2.1", "LICENSE.md", "CREDITS", "RELEASE"}):
        (here / "src" / name).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source / name, here / "src" / name)
    shutil.rmtree(here / "vulkan", ignore_errors=True)
    for name in sorted(needed_by(vulkan, headers)[0]):
        (here / "vulkan" / name).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(vulkan / name, here / "vulkan" / name)
    size = sum(path.stat().st_size for path in (here / "src").rglob("*") if path.is_file())
    print(f"{len(everything)} files, {size / 1e6:.1f} MB")


main()
