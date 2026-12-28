# ft8_lib

By Karlis Goba, MIT licence, see LICENSE. From https://github.com/kgoba/ft8_lib, commit
9fec6ca39886edbf96f4f5e71edc76da5074e871 (23 August 2025). Only the folder `ft8` is here.

One line was changed, in `ft8/decode.c`: an array whose size was worked out while running has a fixed size
now, because the Microsoft compiler cannot do the first. Look for "armchaircopy".
