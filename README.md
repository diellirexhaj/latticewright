<p align="center"><img src="docs/icon.svg" width="76" alt=""></p>

<h1 align="center">Latticewright</h1>

<p align="center">Make a printed part lighter, and know whether it still holds.<br>Free, open source, one program. No cloud, no account.</p>

<p align="center"><a href="#get-it">Get it</a> · <a href="#how-it-works">How it works</a> · <a href="#how-far-you-can-trust-it">How far you can trust it</a> · <a href="#not-in-this-version">Not in this version</a></p>

<p align="center">
<img src="docs/film.webp" width="860" alt="A quick tour. A cut moves through a bracket and shows the lattice inside. Three kinds of cells fill the part. Autograde makes the walls thicker where the force runs. The part bends under the load, coloured by stress. Two results are compared, then the cell lab and the checks against known answers."><br>
<sub>The real program. <a href="docs/latticewright.mp4">Watch it in full size</a> (23 seconds, no sound).</sub>
</p>

A lattice inside a printed part can save half of its weight. The quick way to calculate it is to pretend that the inside is a soft, even material. That says little about the thin walls themselves. Latticewright fills your part with a lattice that is thicker where the stress is. Then it calculates the **real walls**, twice, with cubes of two sizes, and tells you how much the answer can still be off.

![A bracket cut open. Inside is a lattice, coloured by the stress in its walls](docs/stress.png)
<p align="center"><sub>800 N pull at the bearing. Every wall that you see was calculated as it is, not as an average.</sub></p>

## How it works

1. **Open a part.** STL, OBJ, 3MF or STEP, or one of three examples.
2. **Click where it is held and where it is pushed.** Give the force in newtons.
3. **Choose a cell and a weight.** Autograde looks for the stiffest walls that weigh this much. You see them grow.
4. **Prove it.** The finished lattice is solved wall by wall, next to even walls of the same weight.
5. **Check the print.** Walls thinner than your nozzle, closed hollows, loose pieces, overhang.
6. **Export** 3MF or STL, and the proof as a page to read or print.

## What came out for the bracket

| Pulley bracket, 800 N, PETG | Solid | Even walls | Autograde |
| --- | --: | --: | --: |
| Weight | 138.6 g | 67.4 g | 67.4 g |
| Movement at the load | 0.33 mm (averaged) | 0.90 ± 0.05 mm | **0.75 ± 0.04 mm** |
| Stress that 99.9 % of the material stays under | 7.0 MPa (averaged) | 17.7 MPa | **14.0 MPa** |
| Safety, the weaker of walls and layers | not checked | 1.49 | **1.76** |

The same weight, 17 % less movement on the same cubes. On the bend bar it is 16 %. On the wheel it is 51 %, but only for a load at one place of the rim. A wheel that rolls is loaded all around, and that was not calculated. All of these are calculated numbers. Nobody has printed and broken the parts yet.

| | |
| --- | --- |
| ![Wall thickness on the cut, thick where the load runs](docs/walls.png) | ![Two results next to each other](docs/runs.png) |
| Walls from 0.6 to 1.8 mm, thick where the load runs. The histogram is measured on the finished walls. | Two results next to each other, with the difference in numbers. |
| ![Two cells as solids and as bodies of stiffness](docs/cells.png) | ![Eighteen calculations with a known answer](docs/checks.png) |
| 20 cells to compare. The green bodies show how stiff a cell is in each direction. | Calculations with a known answer. You can run them again on your own computer. |

## What is in it

- **Parts.** STL, OBJ and 3MF, with a repair for small faults and a clear answer for large ones. STEP through [stepmesh](https://crates.io/crates/stepmesh). Faces, holes and rounds are found by themselves and get a number.
- **Lattice.** 9 cells from curved sheets and 11 from struts, in rows, around an axis or around a point. Walls are set in real millimetres and stay that way when a cell is stretched. A solid skin, and solid zones behind screws and seats.
- **Walls.** The same everywhere, thicker with the stress, or autograde for a wanted weight.
- **Loads.** Hold a face along all axes or only some, push it in any direction, and use several load cases. The worst one counts.
- **Proof.** Linear elasticity on the real walls, with a multigrid solver. Movement, stress, pull between the printed layers and safety, each with its ±. The program says beforehand how much memory it needs, and refuses what does not fit.
- **Print checks.** Thinnest walls against the nozzle, the twelve thinnest places to fly to, overhang, closed hollows, loose pieces.
- **Files.** 3MF and STL. A surface is only written if it is closed, faces outwards, does not cut through itself and has the calculated volume within 1 %. Then the file is read again and compared.
- **Cell lab.** Stiffness matrix, direction, evenness and the wall for a wanted stiffness, for two cells next to each other.

## Get it

**Windows:** download [latticewright-windows-x64.zip](https://github.com/diellirexhaj/latticewright/releases/latest/download/latticewright-windows-x64.zip), unpack it and start `latticewright.exe`. Nothing gets installed. The file is not signed, so Windows may show "Windows protected your PC". Choose *More info*, then *Run anyway*.

**Or build it** with [Rust](https://rustup.rs) 1.95 or newer:

```
git clone https://github.com/diellirexhaj/latticewright
cd latticewright
cargo run --release
```

It needs a graphics card with OpenGL 3.3. If turning the part is slow, the picture gets coarser while it moves. The *View* menu sets that by hand.

## Without the window

Everything the window does is a command. You can type it at the bottom of the window, or run it in a script:

```
lattice "open bracket; autograde weight 70; prove; check; report bracket.html; export bracket.3mf"
```

With a part of your own:

```
lattice "open arm.step; faces"
lattice "open arm.step; fix face 3; load face 7 0 0 -200; lattice gyroid cell 6; autograde weight 40; prove; export arm.3mf"
```

`lattice help` lists all commands. It ends with 1 as soon as one of them fails.

## How far you can trust it

The program solves problems with a known answer and compares. All 18 are inside of what is allowed. These are the ones that say most:

| Known answer | Known | Latticewright | Off by | Allowed |
| --- | --: | --: | --: | --: |
| Beam, bend with shear (Timoshenko) | 1.1765 mm | 1.1790 mm | +0.21 % | 2 % |
| Stress at a round hole in a block | 2.0455 | 1.9905 | −2.69 % | 5 % |
| The same, estimated from two sizes of cubes | 2.0455 | 2.0363 | −0.45 % | 3 % |
| Thick plate with an oval hole (NAFEMS LE10) | −5.38 MPa | −5.23 MPa | −2.74 % | 5 % |
| Octet lattice with endlessly thin struts (ρ/9) | 0.1111 | 0.1145 | +3.09 % | 5 % |
| Frame of struts, endlessly thin (ρ/3) | 0.3333 | 0.3334 | +0.03 % | 5 % |
| Gyroid of 20 %, against our own finer cubes | 0.0699 | 0.0683 | −2.17 % | 5 % |
| Forces in the supports | 800.0 N | 800.0 N | 0.00 % | 0.1 % |

A gyroid cell was also calculated a second time, with [separate code in Python](tools/second.py) that shares nothing with this program. With 80 cubes along the cell both say 0.0698 of the solid material's stiffness. With 64 cubes they say 0.0692 and 0.0699.

What it does **not** know:

- **Nothing was printed, loaded and broken yet.** The numbers are compared with theory, published answers and a second calculation of one cell, not with real parts. No other program has calculated a whole part with its lattice. The bend bar among the examples is made for that test.
- **It is a linear calculation.** Small movements, and a material that springs back. No fatigue, no impact, no creep, no heat.
- **Buckling is not calculated.** Thin walls under pressure can fold before they break. The program does not see it.
- **The ± is an estimate** from two sizes of cubes. Where we calculated again with much finer cubes, on one cell and two parts, the new answer was inside. That is not a guarantee. Peaks at sharp corners come out too low, which is why safety is read from the stress that 99.9 % of the material stays under.
- **Printed plastic varies.** The values for PETG come from a data sheet. Your printer, your layers and your filament decide. Print the bend bar, load it, and compare.
- **Not for parts that protect people.** Not for climbing, brakes, medicine or aviation.
- **No slicer has opened the files yet.** The program checks them itself, but how a slicer handles millions of small triangles was not tried.
- **The walls fit the loads you set.** Another load, or the same load at another place, needs its own load case.
- **Only Windows 11 has been tried,** with one graphics card, an RTX 4060. Built-in graphics, Linux and macOS may work, but nobody has checked.

## Not in this version

- Walls that follow a position, the distance to a face or a table. Autograde for a wanted safety.
- Cells of your own, and Voronoi struts.
- Pressure, moments and weight as loads. Vibration and buckling.
- Joining and cutting bodies. Shape the part in your CAD program first.
- A measuring tool, and a finer calculation of only the worst places.
- Tables as CSV files. Printing time and cost.
- Matching the material to a printed bar.
- STEP files without a solid body. The program says so and does not guess.

## How fast it is

Measured on a Ryzen 5 5500 with an RTX 4060. The calculations used 4 of its 12 threads.

| What | Time |
| --- | --: |
| Window on the screen | 0.5 s |
| Averaged calculation of the bracket | 0.3 s |
| Autograde | 3.3 s |
| Real walls, 371 000 cubes of 0.6 mm | 2.6 s |
| Real walls, 1.1 million cubes of 0.4 mm | 6.7 s |
| Real walls, 4.1 million cubes of 0.25 mm, 0.8 GB of memory | 21 s |
| 3MF with 3.5 million triangles, written and read again | 24 s |
| One picture while turning, 1920 × 1080 | 3 ms |

## How it is built

| Crate | What is in it |
| --- | --- |
| `engine` | parts, cells, stiffness, the solver, checks and files, without a window and without `unsafe` |
| `ui` | the window, drawn with [egui](https://github.com/emilk/egui), and the shader that draws the part |
| `app` | the two programs, `latticewright` and `lattice` |

The part on the screen is not a mesh. The graphics card follows each ray through the same formula that the solver uses, so you can come as close as you like.

```
cargo test
```

runs all tests, including the 18 known answers. They take about a minute once everything is built.

## License

MIT. The fonts are Inter, under the SIL Open Font License, and Hack, which comes with egui. The licences of all packages inside the program are in [THIRD-PARTY.md](THIRD-PARTY.md).
