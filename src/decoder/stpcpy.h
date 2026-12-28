/* A function that ft8_lib uses and the Microsoft compiler does not have. Put in front of its files. */
static __inline char* stpcpy(char* to, const char* from)
{
    while ((*to = *from++) != 0)
        ++to;
    return to;
}
