"""Build only the QR reader from pinned ZXing-C++ sources, without network access."""
from base64 import b64encode
from hashlib import sha256
from io import BytesIO
from pathlib import Path
import subprocess
import tarfile
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
REVISION = "ec4fed3acc534e1c53b83f2c172dfc5d2b07fb82"  # v3.2.3
DIGEST = "4d46b95dd4e9da3fe9496b102b3ed9f2369f03c64a02d50f6105fe26d1cb390e"
ARCHIVE = HERE.parents[1] / "target" / f"zxing-cpp-{REVISION}.tar.gz"


def compile_decoder():
    if not ARCHIVE.is_file():
        raise SystemExit("Missing pinned ZXing-C++ source. Follow infra/reader/README.md.")
    with ARCHIVE.open("rb") as source:
        data = source.read(2 << 20)
    if sha256(data).hexdigest() != DIGEST:
        raise SystemExit("Unexpected ZXing-C++ source digest")
    with TemporaryDirectory() as tmp:
        with tarfile.open(fileobj=BytesIO(data), mode="r:gz") as archive:
            archive.extractall(tmp, filter="data")
        root = Path(tmp) / f"zxing-cpp-{REVISION}"
        build = Path(tmp) / "build"
        subprocess.run([
            "emcmake", "cmake", "-S", root, "-B", build, "-G", "Unix Makefiles",
            "-DCMAKE_BUILD_TYPE=Release", "-DCMAKE_CXX_FLAGS=-fwasm-exceptions",
            "-DBUILD_SHARED_LIBS=OFF", "-DZXING_DEPENDENCIES=LOCAL", "-DZXING_WRITERS=OFF",
            "-DZXING_EXAMPLES=OFF", "-DZXING_C_API=OFF", "-DZXING_ENABLE_UNICODE=OFF",
            *[f"-DZXING_ENABLE_{fmt}=OFF" for fmt in ("1D", "AZTEC", "DATAMATRIX", "MAXICODE", "PDF417")],
        ], check=True, stdout=subprocess.DEVNULL)
        subprocess.run(["cmake", "--build", build, "--target", "ZXing", "--parallel", "4"],
                       check=True, stdout=subprocess.DEVNULL)
        module = build / "decoder.js"
        subprocess.run([
            "em++", "-std=c++20", "-O3", "-fwasm-exceptions", "-DNDEBUG",
            "-I", root / "core/src", "-I", build / "core", HERE / "decoder.cpp",
            build / "core/libZXing.a", "-o", module, "-sENVIRONMENT=worker", "-sFILESYSTEM=0",
            "-sDYNAMIC_EXECUTION=0", "-sMODULARIZE=1", "-sEXPORT_NAME=createDecoder",
            "-sEXPORTED_FUNCTIONS=_frame_buffer,_decode_frame", "-sEXPORTED_RUNTIME_METHODS=HEAPU8",
            "-sINITIAL_MEMORY=25165824", "-sALLOW_MEMORY_GROWTH=0", "-sSTACK_SIZE=2097152",
            "-sSTACK_OVERFLOW_CHECK=2",
        ], check=True)
        wasm = b64encode(module.with_suffix(".wasm").read_bytes()).decode()
        license_text = (root / "LICENSE").read_text()
        source = f"// ZXing-C++ 3.2.3 · Apache-2.0\n/*\n{license_text}\n*/\n"
        return source + module.read_text() + f'\nconst decoderWasm = "{wasm}";\n'
