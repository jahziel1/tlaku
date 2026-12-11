SELECT blob10 AS controlador, blob11 AS firmware, blob12 AS resultado, blob2 AS error,
       SUM(_sample_interval * double1 * double2) AS conexiones
FROM tlaku_usage
WHERE blob1 = 'machine' AND timestamp > NOW() - INTERVAL '30' DAY
GROUP BY controlador, firmware, resultado, error
ORDER BY conexiones DESC
