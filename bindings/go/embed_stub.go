package htm

// embeddedLib is the library embedded for this platform: none in a source checkout or in a
// build tagged htm_noembed, so the library is loaded from HTM_LIBRARY_PATH. The module as
// published embeds each platform's library, in files that ci/dist.go writes; on Linux they pick
// the glibc or the musl build with detectLinuxLibc (HTM_LIBC=gnu|musl, else /proc/self/maps).
func embeddedLib() (embeddedAsset, bool, error) {
	return embeddedAsset{}, false, nil
}
