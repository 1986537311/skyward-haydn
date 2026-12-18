# The Ace 5 Pro's stock recovery partition

`recovery.img.zst` is the recovery partition of OnePlus's full package
`PKR110_17.0.0.102(CN01)`, as the package writes it, compressed with
`zstd -19`. `recovery.img.sha256` is that partition's own SHA-256, which the
build checks once it has unpacked it.

OnePlus publishes no full package at an address `skyward-pack stock` reads,
so the recovery is not downloaded as the other phones' are: it was taken out
of the package by hand and is kept here, for the workflow that builds this
one phone to make its image on.

# Refreshing it

Take the recovery partition out of the package the phone last installed,
then write both files beside this one:

```shell
zstd -19 -T0 recovery.img -o recovery.img.zst
sha256sum recovery.img > recovery.img.sha256
```

The image is 100 MiB, the whole partition as it is flashed, so the file here
is the size of the package's own, less what the empty room in it compresses
to.
