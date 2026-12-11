SELECT blob10 AS controlador, blob13 AS modo, blob12 AS resultado, blob16 AS duracion, blob17 AS capas,
       SUM(_sample_interval * double2) AS trabajos
FROM tlaku_usage
WHERE blob1 = 'job' AND timestamp > NOW() - INTERVAL '30' DAY
GROUP BY controlador, modo, resultado, duracion, capas
ORDER BY trabajos DESC
