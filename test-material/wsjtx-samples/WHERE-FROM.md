# Recordings to test with

They are recordings of the WSJT-X project, https://github.com/WSJTX/wsjtx, which is under the GPL 3. **They are not in this
repository.** `python tools/samples.py` gets them from their makers, into this folder:

| File | Where it is | SHA-256 |
|---|---|---|
| `210703_133430.wav` | <https://raw.githubusercontent.com/WSJTX/wsjtx/b4f9a431bcf6449df8f37b56de79d48b665b044c/samples/FT8/210703_133430.wav> | 9feb99c275770a6618538026da7decc6b09eb6cf63121e5168fa86dcdf00c2f5 |
| `000000_000002.wav` | <https://raw.githubusercontent.com/WSJTX/wsjtx/b4f9a431bcf6449df8f37b56de79d48b665b044c/samples/FT4/000000_000002.wav> | d9e91fa04ba138a7b9f41b4103823c77ca1c3a9775101f6b14d60935bcd3813b |
| `150426_0918.wav` | <https://raw.githubusercontent.com/WSJTX/wsjtx/b4f9a431bcf6449df8f37b56de79d48b665b044c/samples/WSPR/150426_0918.wav> | 0f1e41e6a94fefd3df9efd8234dd6342dfd7e6675700f70e79e69eec955537da |
| `130418_1742.wav` | <https://raw.githubusercontent.com/WSJTX/wsjtx/b4f9a431bcf6449df8f37b56de79d48b665b044c/samples/JT9/130418_1742.wav> | f2de4eeeb3bed361fc3b3131a772ed419ab06039291472041adc0628611825c6 |
| `130610_2343.wav` | <https://downloads.sourceforge.net/project/wsjt/samples/JT9%2BJT65/130610_2343.wav> | 5f1ac56197afc3373746edea12869ea35e2e6f3798980825c3af8103996bbea4 |
| `DF2ZC_070926_040700.wav` | <https://raw.githubusercontent.com/WSJTX/wsjtx/b4f9a431bcf6449df8f37b56de79d48b665b044c/samples/JT4/JT4A/DF2ZC_070926_040700.WAV> | b7135600a37eaf4943ab05edc87781bb9ce566f66d3d840763b3fb312b3c494b |

Only the tests of what is really received use them. Nothing of them goes into the program. Without them those tests fail,
unless `ARMCHAIR_NO_SAMPLES=1` says that they are left out on purpose.
