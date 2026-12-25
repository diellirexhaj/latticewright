"""Calculates one gyroid cell a second time, to check Latticewright with code that shares nothing with it.

Cubes with 8 corners and full integration, repeated endlessly in all directions, pulled along x, y and z.
Prints how stiff the cell is along x, as a share of the solid material. Needs numpy and scipy:

    python second.py 48 64 80
"""
import sys

import numpy as np
import scipy.sparse as sparse
import scipy.sparse.linalg as solve

POISSON = 0.3


def cube():
    """Stiffness of a cube with E = 1, the forces of a unit strain in it, and the material itself."""
    c = np.zeros((6, 6))
    c[:3, :3] = POISSON / ((1 + POISSON) * (1 - 2 * POISSON))
    shear = 1 / (2 * (1 + POISSON))
    c[range(3), range(3)] += 2 * shear
    c[range(3, 6), range(3, 6)] = shear
    corners = np.array([[i, j, k] for k in (0, 1) for j in (0, 1) for i in (0, 1)])
    side = 2 * corners - 1
    k, f = np.zeros((24, 24)), np.zeros((24, 6))
    g = 0.5 / np.sqrt(3)
    for at in np.array([[a, b, c_] for a in (-g, g) for b in (-g, g) for c_ in (-g, g)]) + 0.5:
        n = np.where(corners == 1, at, 1 - at)
        slope = np.stack([side[:, 0] * n[:, 1] * n[:, 2], side[:, 1] * n[:, 0] * n[:, 2], side[:, 2] * n[:, 0] * n[:, 1]])
        b = np.zeros((6, 24))
        for i, (x, y, z) in enumerate(slope.T):
            b[:, 3 * i : 3 * i + 3] = [[x, 0, 0], [0, y, 0], [0, 0, z], [0, z, y], [z, 0, x], [y, x, 0]]
        k += b.T @ c @ b / 8
        f += b.T @ c / 8
    return k, f, c, corners


def gyroid(n, density):
    t = (np.arange(n) + 0.5) / n * 2 * np.pi
    x, y, z = np.meshgrid(t, t, t, indexing="ij")
    wave = np.abs(np.sin(x) * np.cos(y) + np.sin(y) * np.cos(z) + np.sin(z) * np.cos(x))
    full = np.argwhere(wave <= np.quantile(wave, density))
    k, f, c, corners = cube()
    at = (full[:, None, :] + corners[None]) % n
    dof = ((at[..., 0] * n * n + at[..., 1] * n + at[..., 2])[..., None] * 3 + np.arange(3)).reshape(len(full), 24)
    rows, columns = np.repeat(dof, 24, 1).ravel(), np.tile(dof, (1, 24)).ravel()
    a = sparse.coo_matrix((np.tile(k.ravel(), len(full)), (rows, columns)), shape=(3 * n**3,) * 2).tocsr()
    free = np.unique(dof)[3:]  # one corner is held, or the cell could float away
    a = a[free][:, free]
    first = sparse.diags(1 / a.diagonal())
    s = np.zeros((3, 3))
    for j in range(3):
        push = np.zeros(3 * n**3)
        np.add.at(push, dof.ravel(), np.tile(-f[:, j], len(full)))
        moved = np.zeros(3 * n**3)
        moved[free], failed = solve.cg(a, push[free], rtol=1e-8, M=first, maxiter=20000)
        assert not failed
        s[:, j] = (len(full) * c[:3, j] + (moved[dof] @ f[:, :3]).sum(0)) / n**3
    return len(full) / n**3, 1 / np.linalg.inv(s)[0, 0]


if __name__ == "__main__":
    for n in map(int, sys.argv[1:] or ["48"]):
        density, stiff = gyroid(n, 0.2)
        print(f"{n} cubes, {100 * density:.2f} % filled: {stiff:.4f} of the solid", flush=True)
