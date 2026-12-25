"""Generate tiny synthetic DNGs with only the media tools Photos already uses."""
from pathlib import Path
from struct import pack
import subprocess
import sys


def rgb_tiff():
    return subprocess.check_output([
        'ffmpeg', '-v', 'error', '-f', 'lavfi', '-i', 'testsrc=s=64x48',
        '-frames:v', '1', '-pix_fmt', 'rgb24', '-threads', '1', '-c:v', 'tiff', '-compression_algo', 'raw',
        '-f', 'image2pipe', 'pipe:1',
    ])


def tagged(image, *options):
    return subprocess.check_output([
        'exiftool', '-config', '', '-q', '-o', '-', '-Make=Fixture', '-Model=Fixture Camera',
        '-GPSLatitude=40.25', '-GPSLatitudeRef=N', '-GPSLongitude=73.75', '-GPSLongitudeRef=W',
        *options, '-',
    ], input=image)


def bayer_tiff():
    # A packed 13-bit sensor image exercises readers that need its JPEG SubIFD.
    # Give that JPEG metadata too, to check the photo served to guests is clean.
    jpg = tagged((Path(__file__).resolve().parents[1]/'tests/fixtures/photos-live.jpg').read_bytes())
    raw = b'\x96' * (160 * 120 * 13 // 8)

    def directory(entries):
        return (pack('<H', len(entries)) + b''.join(pack('<HHII', *entry) for entry in entries)
                + pack('<I', 0))

    def main(offset, sub):
        # Uncompressed mosaic, one strip, 2 × 2 red/green/green/blue pattern.
        return directory([
            (254,4,1,0), (256,4,1,160), (257,4,1,120), (258,3,1,13), (259,3,1,1),
            (262,3,1,32803), (273,4,1,offset), (277,3,1,1), (278,4,1,120),
            (279,4,1,len(raw)), (330,4,1,sub), (33421,3,2,0x00020002), (33422,1,4,0x02010100),
        ])

    def preview(offset, bits):
        return directory([
            (254,4,1,1), (256,4,1,80), (257,4,1,60), (258,3,3,bits), (259,3,1,7),
            (262,3,1,6), (273,4,1,offset), (277,3,1,3), (278,4,1,60), (279,4,1,len(jpg)),
        ])

    sub = 8 + len(main(0, 0))
    bits = sub + len(preview(0, 0))
    pixels = bits + 6
    return (b'II*\0\x08\0\0\0' + main(pixels, sub) + preview(pixels + len(raw), bits)
            + pack('<HHH', 8, 8, 8) + raw + jpg)


def dng(embedded=False):
    args = [] if embedded else ['-PhotometricInterpretation#=34892']  # LinearRaw
    return tagged(bayer_tiff() if embedded else rgb_tiff(), *args,
                  '-DNGVersion=1 4 0 0', '-DNGBackwardVersion=1 1 0 0',
                  '-UniqueCameraModel=Fixture Camera', '-ColorMatrix1=1 0 0 0 1 0 0 0 1',
                  '-CalibrationIlluminant1#=21', '-AsShotNeutral=1 1 1')


if __name__ == '__main__':
    sys.stdout.buffer.write(dng('--preview' in sys.argv))
