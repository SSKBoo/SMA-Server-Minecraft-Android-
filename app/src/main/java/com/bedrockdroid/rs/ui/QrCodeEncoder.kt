package com.bedrockdroid.rs.ui

/**
 * Codificador QR estándar ISO/IEC 18004 en Kotlin puro (Modo Byte, ECC Level L, Versiones 1..15).
 * Devuelve una matriz booleana cuadrada incluyendo quiet zone de 4 módulos en cada borde.
 */
object QrCodeEncoder {
    private const val QUIET_ZONE = 4

    // Capacidad de bytes de datos en ECC Level L (versiones 1..15)
    private val DATA_CODEWORDS_L = intArrayOf(
        0, 19, 34, 55, 80, 108, 136, 156, 194, 232, 274, 324, 370, 428, 461, 523
    )

    // (ecCodewordsPerBlock, group1Blocks, group1DataCodewords, group2Blocks, group2DataCodewords)
    private val ECC_SPEC_L = arrayOf(
        intArrayOf(0, 0, 0, 0, 0),
        intArrayOf(7, 1, 19, 0, 0),    // v1
        intArrayOf(10, 1, 34, 0, 0),   // v2
        intArrayOf(15, 1, 55, 0, 0),   // v3
        intArrayOf(20, 1, 80, 0, 0),   // v4
        intArrayOf(26, 1, 108, 0, 0),  // v5
        intArrayOf(18, 2, 68, 0, 0),   // v6
        intArrayOf(20, 2, 78, 0, 0),   // v7
        intArrayOf(24, 2, 97, 0, 0),   // v8
        intArrayOf(30, 2, 116, 0, 0),  // v9
        intArrayOf(18, 2, 68, 2, 69),  // v10
        intArrayOf(20, 4, 81, 0, 0),   // v11
        intArrayOf(24, 2, 92, 2, 93),  // v12
        intArrayOf(26, 4, 107, 0, 0),  // v13
        intArrayOf(30, 3, 115, 1, 116),// v14
        intArrayOf(22, 5, 87, 1, 88)   // v15
    )

    private val ALIGNMENT_POSITIONS = arrayOf(
        intArrayOf(),
        intArrayOf(),                    // v1
        intArrayOf(6, 18),               // v2
        intArrayOf(6, 22),               // v3
        intArrayOf(6, 26),               // v4
        intArrayOf(6, 30),               // v5
        intArrayOf(6, 34),               // v6
        intArrayOf(6, 22, 38),           // v7
        intArrayOf(6, 24, 42),           // v8
        intArrayOf(6, 26, 46),           // v9
        intArrayOf(6, 28, 50),           // v10
        intArrayOf(6, 30, 54),           // v11
        intArrayOf(6, 32, 58),           // v12
        intArrayOf(6, 34, 62),           // v13
        intArrayOf(6, 26, 46, 66),       // v14
        intArrayOf(6, 26, 48, 70)        // v15
    )

    private val GF_EXP = IntArray(512)
    private val GF_LOG = IntArray(256)

    init {
        var x = 1
        for (i in 0 until 255) {
            GF_EXP[i] = x
            GF_LOG[x] = i
            x = x shl 1
            if (x and 0x100 != 0) {
                x = x xor 0x11D
            }
        }
        for (i in 255 until 512) {
            GF_EXP[i] = GF_EXP[i - 255]
        }
    }

    private fun gfMul(a: Int, b: Int): Int {
        if (a == 0 || b == 0) return 0
        return GF_EXP[GF_LOG[a] + GF_LOG[b]]
    }

    private fun rsGeneratorPoly(degree: Int): IntArray {
        var poly = intArrayOf(1)
        for (i in 0 until degree) {
            val next = IntArray(poly.size + 1)
            val root = GF_EXP[i]
            for (j in poly.indices) {
                next[j] = next[j] xor poly[j]
                next[j + 1] = next[j + 1] xor gfMul(poly[j], root)
            }
            poly = next
        }
        return poly
    }

    private fun rsComputeEcc(data: IntArray, ecLen: Int): IntArray {
        val gen = rsGeneratorPoly(ecLen)
        val res = IntArray(ecLen)
        for (b in data) {
            val factor = b xor res[0]
            System.arraycopy(res, 1, res, 0, ecLen - 1)
            res[ecLen - 1] = 0
            if (factor != 0) {
                for (j in 0 until ecLen) {
                    res[j] = res[j] xor gfMul(gen[j + 1], factor)
                }
            }
        }
        return res
    }

    fun selectVersion(byteLength: Int): Int {
        for (v in 1..15) {
            val headerBits = 4 + if (v <= 9) 8 else 16
            val totalBitsNeeded = headerBits + byteLength * 8
            if (totalBitsNeeded <= DATA_CODEWORDS_L[v] * 8) {
                return v
            }
        }
        throw IllegalArgumentException("Payload demasiado largo para QR v1..15 ($byteLength bytes)")
    }

    fun encode(payload: String): Array<BooleanArray> {
        val bytes = payload.toByteArray(Charsets.UTF_8)
        val version = selectVersion(bytes.size)
        val size = 17 + 4 * version

        val dataCodewords = buildDataCodewords(bytes, version)
        val interleavedBits = interleaveAndAddEcc(dataCodewords, version)

        val functionMask = Array(size) { BooleanArray(size) }
        val baseModules = Array(size) { BooleanArray(size) }
        placeFunctionPatterns(baseModules, functionMask, version, size)

        var bestMask = 0
        var bestPenalty = Int.MAX_VALUE
        var bestMatrix: Array<BooleanArray>? = null

        for (mask in 0 until 8) {
            val candidate = Array(size) { y -> baseModules[y].clone() }
            placeDataBits(candidate, functionMask, interleavedBits, size, mask)
            writeFormatInfo(candidate, size, mask)
            if (version >= 7) {
                writeVersionInfo(candidate, size, version)
            }
            val penalty = computePenalty(candidate, size)
            if (penalty < bestPenalty) {
                bestPenalty = penalty
                bestMask = mask
                bestMatrix = candidate
            }
        }

        val finalCore = bestMatrix ?: baseModules
        // Re-apply format info for winning mask (already applied in loop, kept for clarity)
        val paddedSize = size + QUIET_ZONE * 2
        val result = Array(paddedSize) { BooleanArray(paddedSize) }
        for (y in 0 until size) {
            for (x in 0 until size) {
                result[y + QUIET_ZONE][x + QUIET_ZONE] = finalCore[y][x]
            }
        }
        return result
    }

    private fun buildDataCodewords(bytes: ByteArray, version: Int): IntArray {
        val capacity = DATA_CODEWORDS_L[version]
        val bits = ArrayList<Int>(capacity * 8)
        fun pushBits(value: Int, count: Int) {
            for (i in (count - 1) downTo 0) {
                bits.add((value ushr i) and 1)
            }
        }

        // Byte mode indicator: 0100
        pushBits(0b0100, 4)
        // Character count indicator: 8 bits (v1..9) or 16 bits (v10..15)
        pushBits(bytes.size, if (version <= 9) 8 else 16)
        for (b in bytes) {
            pushBits(b.toInt() and 0xFF, 8)
        }
        // Terminator (up to 4 zeros)
        val maxBits = capacity * 8
        val term = minOf(4, maxBits - bits.size)
        repeat(term) { bits.add(0) }
        // Pad to byte boundary
        while (bits.size % 8 != 0) {
            bits.add(0)
        }
        // Pad codewords 0xEC, 0x11
        val codewords = IntArray(capacity)
        val byteCount = bits.size / 8
        for (i in 0 until byteCount) {
            var v = 0
            for (j in 0 until 8) {
                v = (v shl 1) or bits[i * 8 + j]
            }
            codewords[i] = v
        }
        var padIdx = 0
        for (i in byteCount until capacity) {
            codewords[i] = if (padIdx % 2 == 0) 0xEC else 0x11
            padIdx++
        }
        return codewords
    }

    private fun interleaveAndAddEcc(dataCodewords: IntArray, version: Int): BooleanArray {
        val spec = ECC_SPEC_L[version]
        val ecLen = spec[0]
        val g1Count = spec[1]
        val g1DataLen = spec[2]
        val g2Count = spec[3]
        val g2DataLen = spec[4]

        val totalBlocks = g1Count + g2Count
        val dataBlocks = Array(totalBlocks) { IntArray(0) }
        val eccBlocks = Array(totalBlocks) { IntArray(0) }

        var offset = 0
        for (b in 0 until totalBlocks) {
            val len = if (b < g1Count) g1DataLen else g2DataLen
            val slice = dataCodewords.copyOfRange(offset, offset + len)
            offset += len
            dataBlocks[b] = slice
            eccBlocks[b] = rsComputeEcc(slice, ecLen)
        }

        val maxDataLen = maxOf(g1DataLen, g2DataLen)
        val allBytes = ArrayList<Int>(dataCodewords.size + totalBlocks * ecLen)
        for (i in 0 until maxDataLen) {
            for (b in 0 until totalBlocks) {
                if (i < dataBlocks[b].size) {
                    allBytes.add(dataBlocks[b][i])
                }
            }
        }
        for (i in 0 until ecLen) {
            for (b in 0 until totalBlocks) {
                allBytes.add(eccBlocks[b][i])
            }
        }

        val bitList = BooleanArray(allBytes.size * 8)
        for (i in allBytes.indices) {
            val cw = allBytes[i]
            for (bit in 0 until 8) {
                bitList[i * 8 + bit] = ((cw ushr (7 - bit)) and 1) == 1
            }
        }
        return bitList
    }

    private fun placeFunctionPatterns(
        modules: Array<BooleanArray>,
        isFunc: Array<BooleanArray>,
        version: Int,
        size: Int
    ) {
        fun setFunc(x: Int, y: Int, dark: Boolean) {
            if (x in 0 until size && y in 0 until size) {
                modules[y][x] = dark
                isFunc[y][x] = true
            }
        }

        fun drawFinder(ox: Int, oy: Int) {
            for (dy in -1..7) {
                for (dx in -1..7) {
                    val x = ox + dx
                    val y = oy + dy
                    if (x !in 0 until size || y !in 0 until size) continue
                    val dark = if (dx in 0..6 && dy in 0..6) {
                        dx == 0 || dx == 6 || dy == 0 || dy == 6 || (dx in 2..4 && dy in 2..4)
                    } else {
                        false
                    }
                    setFunc(x, y, dark)
                }
            }
        }

        drawFinder(0, 0)
        drawFinder(size - 7, 0)
        drawFinder(0, size - 7)

        // Alignment patterns
        val align = ALIGNMENT_POSITIONS[version]
        for (cy in align) {
            for (cx in align) {
                if (isFunc[cy][cx]) continue
                for (dy in -2..2) {
                    for (dx in -2..2) {
                        val dark = kotlin.math.max(kotlin.math.abs(dx), kotlin.math.abs(dy)) != 1
                        setFunc(cx + dx, cy + dy, dark)
                    }
                }
            }
        }

        // Timing patterns
        for (i in 8 until size - 8) {
            val dark = i % 2 == 0
            if (!isFunc[6][i]) setFunc(i, 6, dark)
            if (!isFunc[i][6]) setFunc(6, i, dark)
        }

        // Dark module
        setFunc(8, size - 8, true)

        // Reserve format info areas
        for (i in 0..8) {
            if (i != 6) {
                isFunc[8][i] = true
                isFunc[i][8] = true
            }
        }
        for (i in 0 until 8) {
            isFunc[8][size - 1 - i] = true
            if (i < 7) isFunc[size - 1 - i][8] = true
        }

        // Reserve version info areas for v >= 7
        if (version >= 7) {
            for (i in 0 until 6) {
                for (j in 0 until 3) {
                    isFunc[i][size - 11 + j] = true
                    isFunc[size - 11 + j][i] = true
                }
            }
        }
    }

    private fun placeDataBits(
        modules: Array<BooleanArray>,
        isFunc: Array<BooleanArray>,
        bits: BooleanArray,
        size: Int,
        mask: Int
    ) {
        var bitIdx = 0
        var upward = true
        var col = size - 1
        while (col > 0) {
            if (col == 6) col-- // Skip vertical timing column
            for (i in 0 until size) {
                val y = if (upward) size - 1 - i else i
                for (dx in 0..1) {
                    val x = col - dx
                    if (!isFunc[y][x]) {
                        val rawBit = if (bitIdx < bits.size) bits[bitIdx] else false
                        bitIdx++
                        val invert = when (mask) {
                            0 -> (y + x) % 2 == 0
                            1 -> y % 2 == 0
                            2 -> x % 3 == 0
                            3 -> (y + x) % 3 == 0
                            4 -> ((y / 2) + (x / 3)) % 2 == 0
                            5 -> ((y * x) % 2) + ((y * x) % 3) == 0
                            6 -> (((y * x) % 2) + ((y * x) % 3)) % 2 == 0
                            7 -> (((y + x) % 2) + ((y * x) % 3)) % 2 == 0
                            else -> false
                        }
                        modules[y][x] = rawBit xor invert
                    }
                }
            }
            upward = !upward
            col -= 2
        }
    }

    private fun writeFormatInfo(modules: Array<BooleanArray>, size: Int, mask: Int) {
        // ECC Level L = 01
        val data = (0b01 shl 3) or mask
        var rem = data
        repeat(10) {
            rem = (rem shl 1) xor (((rem ushr 9) and 1) * 0x537)
        }
        val bits = ((data shl 10) or rem) xor 0x5412

        for (i in 0..5) {
            val dark = ((bits ushr i) and 1) == 1
            modules[8][i] = dark
            modules[size - 1 - i][8] = dark
        }
        modules[8][7] = ((bits ushr 6) and 1) == 1
        modules[size - 7][8] = ((bits ushr 6) and 1) == 1
        modules[8][8] = ((bits ushr 7) and 1) == 1
        modules[8][size - 8] = ((bits ushr 7) and 1) == 1
        modules[7][8] = ((bits ushr 8) and 1) == 1
        modules[8][size - 7] = ((bits ushr 8) and 1) == 1
        for (i in 9..14) {
            val dark = ((bits ushr i) and 1) == 1
            modules[14 - i][8] = dark
            modules[8][size - 15 + i] = dark
        }
    }

    private fun writeVersionInfo(modules: Array<BooleanArray>, size: Int, version: Int) {
        var rem = version
        repeat(12) {
            rem = (rem shl 1) xor (((rem ushr 11) and 1) * 0x1F25)
        }
        val bits = (version shl 12) or rem
        for (i in 0 until 18) {
            val dark = ((bits ushr i) and 1) == 1
            val a = size - 11 + (i % 3)
            val b = i / 3
            modules[a][b] = dark
            modules[b][a] = dark
        }
    }

    private fun computePenalty(modules: Array<BooleanArray>, size: Int): Int {
        var penalty = 0
        // N1: 5+ consecutive same-color modules in row/col
        for (y in 0 until size) {
            var runColor = modules[y][0]
            var runLen = 1
            for (x in 1 until size) {
                if (modules[y][x] == runColor) {
                    runLen++
                } else {
                    if (runLen >= 5) penalty += 3 + (runLen - 5)
                    runColor = modules[y][x]
                    runLen = 1
                }
            }
            if (runLen >= 5) penalty += 3 + (runLen - 5)
        }
        for (x in 0 until size) {
            var runColor = modules[0][x]
            var runLen = 1
            for (y in 1 until size) {
                if (modules[y][x] == runColor) {
                    runLen++
                } else {
                    if (runLen >= 5) penalty += 3 + (runLen - 5)
                    runColor = modules[y][x]
                    runLen = 1
                }
            }
            if (runLen >= 5) penalty += 3 + (runLen - 5)
        }
        // N2: 2x2 blocks
        for (y in 0 until size - 1) {
            for (x in 0 until size - 1) {
                val c = modules[y][x]
                if (modules[y][x + 1] == c && modules[y + 1][x] == c && modules[y + 1][x + 1] == c) {
                    penalty += 3
                }
            }
        }
        // N4: dark ratio
        var darkCount = 0
        for (y in 0 until size) {
            for (x in 0 until size) {
                if (modules[y][x]) darkCount++
            }
        }
        val total = size * size
        val k = kotlin.math.abs(darkCount * 20 - total * 10) / total
        penalty += k * 10
        return penalty
    }
}
